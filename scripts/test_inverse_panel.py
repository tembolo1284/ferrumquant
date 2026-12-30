import gzip, io, unittest
from inverse_panel import MODES, START, STEP, select_panel, summarize
from select_inverse_sample import fields, select

T=START+STEP

def tape():
    rows=[]
    for term,end in [("26JAN24",1706256000000000),("29MAR24",1711699200000000)]:
        for k in (34000,37000,40000,43000,46000):
            side,kind=("P","put") if k<40000 else ("C","call")
            rows.append(f"deribit,BTC-{term}-{k}-{side},{T},{T},{kind},{k},{end},BTC-{term},40000,.01,.02,.03,40,50,60,1,1")
    return rows

def encode(rows):
    return gzip.compress(("\n".join([",".join(fields)]+rows)+"\n").encode())

def advance(n):
    return tape()[0].replace(f",{T},{T},",f",{T+n},{T+n},")

def fixture():
    _,sample=select_panel(io.BytesIO(encode(tape()+[advance(2*STEP+1)])))
    events=[]
    for i,line in enumerate(sample.splitlines()):
        cut,symbol=line.split()[:2]
        key=f"{cut} BTC {symbol}"
        if i%5 in (0,4):
            events.append("edge "+key)
        else:
            for m in MODES:
                lag="" if i<10 else " lag .02 0 1"
                events.append(f"score {key} {m} 40000 1 .01 .03 .02 0 1 .02 0 1 .02 0 1 {i} 1369 0 .50"+lag)
    return sample,"\n".join(events)

class Panel(unittest.TestCase):
    def test_old_selection_and_strict_watermark(self):
        raw=encode(tape()+[advance(STEP+1)])
        cuts,rows=select_panel(io.BytesIO(raw))
        self.assertEqual((len(cuts),rows),(2,select(raw)[1]))
        self.assertEqual(select_panel(io.BytesIO(encode(tape())))[1],"")

    def test_later_bad_book_invalidates_without_backfill(self):
        raw=encode(tape()+[advance(1).replace(".01,",","),advance(STEP+1)])
        cuts,rows=select_panel(io.BytesIO(raw))
        self.assertEqual(len(rows.splitlines()),10)
        self.assertEqual(cuts[1][1]["missing_or_invalid"],1)

    def test_clock_regression(self):
        with self.assertRaises(ValueError):
            select_panel(io.BytesIO(encode([advance(2),advance(1)])))

    def test_repeated_targets_and_switches(self):
        r=summarize(*fixture())
        self.assertEqual((r["targets"],r["fresh"],r["repeated"]),(6,0,6))
        self.assertEqual(r["Shared"]["counts"]["switches"],6)

    def test_missing_mode_and_duplicate(self):
        sample,log=fixture()
        for bad in [log.replace("Shared","Unknown",1),log+"\n"+log.splitlines()[0],log.rsplit("\n",1)[0]]:
            with self.assertRaises(ValueError):
                summarize(sample,bad)

    def test_lag_failure_is_counted(self):
        sample,log=fixture()
        r=summarize(sample,log.replace(" lag .02 0 1"," lag-reject crossing"))
        self.assertEqual(r["Shared"]["counts"]["lag_rejected"],6)
        self.assertEqual(r["Shared"]["paired_prior"]["n"],0)

    def test_lag_cannot_skip_a_cut(self):
        sample,log=fixture()
        def drop(text):
            return "\n".join(s for s in text.splitlines() if str(T+STEP) not in s)
        with self.assertRaises(ValueError):
            summarize(drop(sample),drop(log))

if __name__=="__main__":
    unittest.main()
