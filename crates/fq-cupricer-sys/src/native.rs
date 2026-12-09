use std::mem::size_of;
use std::{
    ffi::{c_char, c_void},
    fmt,
    marker::PhantomData,
    ptr::NonNull,
    rc::Rc,
};

pub const CPU: u32 = 0;
pub const CUDA: u32 = 1;
pub const AUTO: u32 = 2;
const ABI: u32 = 1;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct ContextConfig {
    size: u32,
    version: u32,
    backend: u32,
    workers: u32,
    device: i32,
    reserved: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct Config {
    pub size: u32,
    pub version: u32,
    pub paths: u64,
    pub seed: u64,
    pub antithetic: u32,
    pub reserved: u32,
}

impl Config {
    pub fn new(paths: u64, seed: u64, antithetic: bool) -> Self {
        Self { size: size_of::<Self>() as u32, version: ABI, paths, seed, antithetic: u32::from(antithetic), reserved: 0 }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct European {
    pub size: u32,
    pub version: u32,
    pub forward: f64,
    pub strike: f64,
    pub discount: f64,
    pub volatility: f64,
    pub expiry: f64,
    pub kind: u32,
    pub reserved: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct Estimate {
    pub size: u32,
    pub version: u32,
    pub price: f64,
    pub standard_error: f64,
    pub observations: u64,
    pub paths: u64,
    pub requested: u32,
    pub actual: u32,
    pub fallback: i32,
    pub reserved: u32,
}

#[repr(C)]
struct CError {
    status: i32,
    message: [c_char; 256],
}

impl Default for CError {
    fn default() -> Self {
        Self { status: 0, message: [0; 256] }
    }
}

impl CError {
    fn error(&self, code: i32) -> Error {
        let bytes: Vec<u8> = self.message.iter().take_while(|&&x| x != 0).map(|&x| x as u8).collect();

        Error { code, message: String::from_utf8_lossy(&bytes).into_owned() }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub code: i32,
    pub message: String,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "cuPricer status {}: {}", self.code, self.message)
    }
}

impl std::error::Error for Error {}

fn protocol(message: &str) -> Error {
    Error { code: -1, message: message.into() }
}

unsafe extern "C" {
    fn cup_abi_version() -> u32;
    fn cup_context_create_v1(config: *const ContextConfig, output: *mut *mut c_void, error: *mut CError) -> i32;
    fn cup_context_destroy(context: *mut c_void) -> i32;
    fn cup_price_european_v1(
        context: *mut c_void,
        options: *const European,
        count: u64,
        config: *const Config,
        output: *mut Estimate,
        capacity: u64,
        result_size: u32,
        error: *mut CError,
    ) -> i32;
}

// The C probe in build.rs checks the matching header; these check Rust layout.
const _: () = {
    assert!(size_of::<ContextConfig>() == 24);
    assert!(size_of::<Config>() == 32);
    assert!(size_of::<European>() == 56);
    assert!(size_of::<Estimate>() == 56);
    assert!(size_of::<CError>() == 260);
    assert!(std::mem::offset_of!(European, forward) == 8);
    assert!(std::mem::offset_of!(European, kind) == 48);
    assert!(std::mem::offset_of!(Config, paths) == 8);
    assert!(std::mem::offset_of!(Estimate, observations) == 24);
    assert!(std::mem::offset_of!(Estimate, fallback) == 48);
};

/// Owns one native handle. Intentionally neither Send nor Sync.
#[derive(Debug)]
pub struct Context {
    handle: Option<NonNull<c_void>>,
    not_send_sync: PhantomData<Rc<()>>,
}

impl Context {
    pub fn create(backend: u32, workers: u32, device: i32) -> Result<Self, Error> {
        // SAFETY: No arguments and no ownership transfer.
        if unsafe { cup_abi_version() } != ABI {
            return Err(protocol("ABI version mismatch"));
        }

        let config = ContextConfig { size: size_of::<ContextConfig>() as u32, version: ABI, backend, workers, device, reserved: 0 };
        let mut handle = std::ptr::null_mut();
        let mut error = CError::default();

        // SAFETY: Correct layouts, valid distinct storage; native create owns no inputs.
        let status = unsafe { cup_context_create_v1(&config, &mut handle, &mut error) };

        if status != 0 {
            return Err(error.error(status));
        }

        let handle = NonNull::new(handle).ok_or_else(|| protocol("successful create returned NULL"))?;

        Ok(Self { handle: Some(handle), not_send_sync: PhantomData })
    }

    pub fn price(&mut self, options: &[European], config: Config) -> Result<Vec<Estimate>, Error> {
        if options.is_empty() || options.len() > 256 {
            return Err(protocol("batch size must be 1..256"));
        }

        let handle = self.handle.ok_or_else(|| protocol("closed context"))?;
        let mut output = vec![Estimate::default(); options.len()];
        let mut error = CError::default();

        // SAFETY: Exclusive handle borrow, initialized compatible arrays, matching capacity.
        // The native library retains none of these borrowed pointers after return.
        let status = unsafe {
            cup_price_european_v1(
                handle.as_ptr(),
                options.as_ptr(),
                options.len() as u64,
                &config,
                output.as_mut_ptr(),
                output.len() as u64,
                size_of::<Estimate>() as u32,
                &mut error,
            )
        };

        if status != 0 {
            return Err(error.error(status));
        }

        if output.iter().any(|r| r.size != size_of::<Estimate>() as u32 || r.version != ABI || r.reserved != 0) {
            return Err(protocol("result layout/version mismatch"));
        }

        Ok(output)
    }

    /// Explicit cleanup reports failures. The handle is consumed even on error.
    pub fn close(mut self) -> Result<(), Error> {
        let Some(handle) = self.handle.take() else {
            return Ok(());
        };

        // SAFETY: Unique live handle; take prevents Drop from destroying it again.
        let status = unsafe { cup_context_destroy(handle.as_ptr()) };

        if status == 0 { Ok(()) } else { Err(Error { code: status, message: "native context cleanup failed".into() }) }
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            // SAFETY: Unique live handle. Drop cannot report cleanup failures; use close.
            let _ = unsafe { cup_context_destroy(handle.as_ptr()) };
        }
    }
}

mod risk;
pub use risk::Stencil;
