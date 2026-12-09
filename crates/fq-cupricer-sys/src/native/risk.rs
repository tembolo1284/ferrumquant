use super::*;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct Stencil {
    pub size: u32,
    pub version: u32,
    pub leg_count: u32,
    pub reserved: u32,
    pub legs: [European; 3],
    pub coefficients: [f64; 3],
}

const _: () = {
    assert!(size_of::<Stencil>() == 208);
    assert!(std::mem::offset_of!(Stencil, legs) == 16);
    assert!(std::mem::offset_of!(Stencil, coefficients) == 184);
};

unsafe extern "C" {
    fn cup_stencil_api_version() -> u32;

    fn cup_evaluate_stencils_v1(
        context: *mut c_void,
        requests: *const Stencil,
        count: u64,
        config: *const Config,
        output: *mut Estimate,
        capacity: u64,
        result_size: u32,
        error: *mut CError,
    ) -> i32;
}

impl Context {
    pub fn evaluate(
        &mut self,
        requests: &[Stencil],
        config: Config,
    ) -> Result<Vec<Estimate>, Error> {
        if requests.is_empty() || requests.len() > 256 {
            return Err(protocol("stencil batch size must be 1..256"));
        }

        // SAFETY: No arguments and no ownership transfer.
        if unsafe { cup_stencil_api_version() } != 1 {
            return Err(protocol("stencil API version mismatch"));
        }

        let handle = self.handle.ok_or_else(|| protocol("closed context"))?;
        let mut output = vec![Estimate::default(); requests.len()];
        let mut error = CError::default();

        // SAFETY: Exclusive live handle, compatible arrays and capacities.
        // No pointers are retained after the synchronous call.
        let status = unsafe {
            cup_evaluate_stencils_v1(
                handle.as_ptr(),
                requests.as_ptr(),
                requests.len() as u64,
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

        if output.iter().any(|r| {
            r.size != size_of::<Estimate>() as u32
                || r.version != ABI
                || r.reserved != 0
        }) {
            return Err(protocol("stencil result layout/version mismatch"));
        }

        Ok(output)
    }
}
