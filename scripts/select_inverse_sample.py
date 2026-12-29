# Offline selector for a bounded prefix of the 2024-01-01 Deribit options CSV.
import collections, csv, gzip, io, json, math, re, sys, zlib
from pathlib import Path

fields="exchange symbol timestamp local_timestamp type strike_price expiration underlying_index underlying_price bid_price mark_price ask_price bid_iv mark_iv ask_iv bid_amount ask_amount".split()

def select(raw):
    buf=zlib.decompressobj(31).decompress(raw,24_000_000)
    lines=buf[:buf.rfind(b"\n")+1].decode("utf-8-sig")
    cuts=[1704067205000000,1704067210000000]
    latest={c:{} for c in cuts}
    first=last=None
    reader=csv.DictReader(io.StringIO(lines))
    names=reader.fieldnames or []
    if len(set(names))!=len(names) or not set(fields)<=set(names):
        raise ValueError("unexpected options_chain header")
    for r in reader:
        recv=int(r["local_timestamp"])
        if last is not None and recv<last:
            raise ValueError("arrival order")
        first=first or recv
        last=recv
        if recv>cuts[-1]:
            break
        name=r["symbol"]
        if r["exchange"]!="deribit" or not re.fullmatch(r"(BTC|ETH)-(26JAN24|29MAR24)-[0-9]+-[CP]",name):
            continue
        for cut in cuts:
            if recv<=cut:
                latest[cut][name]=r
    result=[]
    counts=collections.Counter()
    for cut,bucket in latest.items():
        if first is None or not first<=cut<last:
            counts["uncovered_cut"]+=1
            continue
        pool=collections.defaultdict(list)
        for name,r in bucket.items():
            asset,term,k,kind=name.split("-")
            if r["underlying_index"] not in (asset+"-"+term,"SYN."+asset+"-"+term):
                counts["other_index"]+=1
                continue
            ts=int(r["timestamp"])
            recv=int(r["local_timestamp"])
            if ts>recv or cut-ts>10_000_000:
                counts["clock"]+=1
                continue
            try:
                f,b,m,a,bi,mi,ai,bs,az=[float(r[key]) for key in
                    "underlying_price bid_price mark_price ask_price bid_iv mark_iv ask_iv bid_amount ask_amount".split()]
                if not all(math.isfinite(x) and x>0 for x in (f,b,m,a,bi,mi,ai,bs,az)):
                    raise ValueError()
            except (ValueError,TypeError):
                counts["missing_or_invalid"]+=1
                continue
            if b>a:
                counts["crossed"]+=1
                continue
            end=int(r["expiration"])
            if end!={"26JAN24":1706256000000000,"29MAR24":1711699200000000}[term] or float(r["strike_price"])!=int(k) or r["type"]!={"P":"put","C":"call"}[kind]:
                raise ValueError("contract mismatch")
            x=int(k)/f
            if (kind=="P")!=(x<1):
                counts["other_side"]+=1
                continue
            row=[cut,name,ts,recv,end//1000,k,f,b,m,a,bi,mi,ai]
            pool[asset,term].append((x,name,row))
            counts["eligible"]+=1
        for asset in ["BTC","ETH"]:
            chosen=[]
            for term in ["26JAN24","29MAR24"]:
                for target in [0.85,0.925,1.0,1.075,1.15]:
                    nearby=[v for v in pool[asset,term] if abs(v[0]-target)<=0.035]
                    if nearby:
                        chosen.append(min(nearby,key=lambda v:(abs(v[0]-target),v[1]))[2])
            counts[asset+"_"+str(cut)]=len(chosen)
            if len(chosen)==10:
                result.extend(chosen)
    return counts,"".join(" ".join(map(str,r))+"\n" for r in result)

def self_test():
    t=1704067205000000
    lines=[",".join(fields)]
    for term,end in [("26JAN24",1706256000000000),("29MAR24",1711699200000000)]:
        for k in (34000,37000,40000,43000,46000):
            side,kind=("P","put") if k<40000 else ("C","call")
            lines.append(f"deribit,BTC-{term}-{k}-{side},{t},{t},{kind},{k},{end},BTC-{term},40000,.01,.02,.03,40,50,60,1,1")
    def read(rows):
        return select(gzip.compress(("\n".join(rows)+"\n").encode()))
    if read(lines)[1]:
        raise ValueError("cutoff truncated")
    bad=lines[-1].replace(f",{t},{t},",f",{t},{t+1},").replace(".01,",",")
    counts,text=read(lines+[bad,bad.replace(str(t+1),str(t+5000001))])
    if len(text.splitlines())!=10 or counts["missing_or_invalid"]!=1 or counts["BTC_1704067210000000"]!=9:
        raise ValueError("selection drift")

if __name__=="__main__":
    if sys.argv[1:]==["--check"]:
        self_test()
        sys.exit(0)
    with Path(sys.argv[1]).open("rb") as f:
        counts,rows=select(f.read(4194304))
    with Path(sys.argv[2]).open("x") as f:
        f.write(rows)
    print(json.dumps(counts,sort_keys=True))
