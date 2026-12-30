"""Ordered arrival replay of a bounded Deribit options_chain prefix."""
import collections, csv, gzip, math, re
from select_inverse_sample import fields, choose

START=1704067200000000
STEP=5_000_000
MODES=("PerExpiry","Shared")

def require(ok,why):
    if not ok:
        raise ValueError(why)

def lines(f):
    used=0
    with gzip.GzipFile(fileobj=f) as stream:
        while True:
            try:
                b=stream.readline(8193)
            except EOFError:
                return
            if not b:
                return
            used+=len(b)
            require(len(b)<=8192 and used<=320_000_000,"CSV limit")
            if not b.endswith(b"\n"):
                return
            yield b.decode("utf-8-sig")

def select_panel(f):
    reader=csv.DictReader(lines(f))
    header=reader.fieldnames or []
    require(len(header)==len(set(header)) and set(fields)<=set(header),"header")
    cut=START+STEP
    end=START+24*STEP
    book,counts,rows={},[],[]
    last=first=None
    for r in reader:
        t=int(r["local_timestamp"])
        require(last is None or t>=last,"arrival order")
        first=first or t
        last=t
        while t>cut:
            counter=collections.Counter()
            if first<=cut:
                rows.extend(choose(cut,book,counter))
            else:
                counter["uncovered"]=1
            counts.append([cut,dict(counter)])
            cut+=STEP
            if cut>end:
                break
        if cut>end:
            break
        name=r["symbol"]
        if r["exchange"]=="deribit" and re.fullmatch(r"(BTC|ETH)-(26JAN24|29MAR24)-[0-9]+-[CP]",name):
            book[name]=r
    return counts,"".join(" ".join(map(str,r))+"\n" for r in rows)

def stats(rows,i):
    if not rows:
        return dict(n=0)
    e=[float(r[i+1]) for r in rows]
    return dict(n=len(rows),inside=sum(int(r[i+2]) for r in rows),
                below_bid=sum(float(r[i])<float(r[7]) for r in rows),
                above_ask=sum(float(r[i])>float(r[8]) for r in rows),
                scaled_rms=math.sqrt(math.fsum(x*x for x in e)/len(e)))

def summarize(sample,log):
    quotes={}
    seen=set()
    for line in sample.splitlines():
        t=line.split()
        cut,name=int(t[0]),t[1]
        event=(name,t[2])
        require((cut,name) not in quotes,"duplicate observation")
        prev=quotes.get((cut-STEP,name))
        sides=(float(t[7]),float(t[9]))
        quotes[cut,name]=(sides,event not in seen,bool(prev and prev[0]!=sides))
        seen.add(event)
    out={}
    for line in log.splitlines():
        t=line.split()
        key=(int(t[1]),t[3])
        require(key in quotes and t[3].startswith(t[2]+"-"),"unknown symbol")
        if t[0]=="edge":
            require(len(t)==4 and key not in out,"duplicate edge")
            out[key]=None
            continue
        require(t[0] in ("score","reject") and t[4] in MODES,"record")
        group=out.setdefault(key,{})
        require(group is not None and t[4] not in group,"duplicate score")
        group[t[4]]=t
    require(out.keys()==quotes.keys(),"missing results")
    records={k:g for k,g in out.items() if g is not None}
    require(len(records)*5==len(out)*3 and all(set(g)==set(MODES) for g in records.values()),"pairing")
    later=[k for k in records if k[0]>START+2*STEP]
    report=dict(targets=len(later),fresh=sum(quotes[k][1] for k in later),
                changed=sum(quotes[k][2] for k in later))
    report["repeated"]=len(later)-report["fresh"]
    for mode in MODES:
        groups=collections.defaultdict(list)
        counts=collections.Counter()
        for k,g in records.items():
            t=g[mode]
            cut,name=k
            later_cut=cut>START+2*STEP
            if t[0]=="reject":
                counts["rejected"]+=int(later_cut)
                continue
            prev=records.get((cut-STEP,name),{}).get(mode)
            lag=bool(prev and prev[0]=="score")
            require(len(t)>=22 and (len(t)>22)==lag,"lag coverage")
            if lag:
                require((t[22]=="lag" and len(t)==26) or t[22]=="lag-reject","lag record")
            require(int(t[19])==1369 and 0<=int(t[18])<1369 and 0<=int(t[20])<1369,"trial counts")
            bid,ask=quotes[k][0]
            require((bid,ask)==tuple(map(float,t[7:9])),"quote mismatch")
            reused=lag and t[22]=="lag"
            for i in ([9,12,15,23] if reused else [9,12,15]):
                p,e=map(float,t[i:i+2])
                expected=(p-(bid+ask)/2)/max((ask-bid)/2,0.0001)
                require(math.isfinite(p) and math.isclose(e,expected,abs_tol=1e-9)
                        and int(t[i+2])==int(bid<=p<=ask),"residual")
            if not later_cut:
                continue
            counts["scored"]+=1
            if lag:
                counts["transitions"]+=1
                counts["switches"]+=int(t[18]!=prev[18])
                counts["lag_rejected"]+=int(not reused)
            x=float(t[6])
            bucket="low" if x<0.96 else "high" if x>1.04 else "central"
            labels=["all",t[2],name.split("-")[1],bucket,"fresh" if quotes[k][1] else "repeat"]
            if quotes[k][2]:
                labels.append("changed")
            for label in labels:
                groups[label].append(t)
            if reused:
                groups["paired"].append(t)
        paired=groups.pop("paired",[])
        require(counts["scored"]+counts["rejected"]==len(later),"denominator")
        report[mode]=dict(counts=dict(counts),linear=stats(groups["all"],9),fixed=stats(groups["all"],12),
            selected={k:stats(v,15) for k,v in groups.items()},
            paired_current=stats(paired,15),paired_prior=stats(paired,23))
    return report

def replay(archive,exe,output):
    import json, subprocess
    output.mkdir()
    with archive.open("rb") as f:
        cuts,sample=select_panel(f)
    path=output/"panel.txt"
    path.write_text(sample)
    require(sample,"no complete groups")
    cmd=[str(exe),str(path),"--panel"]
    raw=subprocess.check_output(cmd)
    (output/"panel.log").write_bytes(raw)
    stats=summarize(sample,raw.decode())
    stats.update(cuts=cuts,groups=len(sample.splitlines())//10,scheduled=24)
    (output/"summary.json").write_text(json.dumps(stats,sort_keys=True,indent=2)+"\n")
    return stats

if __name__=="__main__":
    from pathlib import Path
    import sys
    replay(*map(Path,sys.argv[1:]))
