import struct, sys, os, json, math, glob
def table(path):
    b=open(path,'rb').read()
    def header(off):
        cards={}; i=off
        while True:
            c=b[i:i+80].decode('latin-1'); i+=80
            k=c[:8].strip()
            if k=='END': break
            if c[8:10]=='= ':
                v=c[10:].split('/')[0].strip().strip("'").strip()
                cards[k]=v
        return cards, ((i+2879)//2880)*2880
    h0,o=header(0)
    h1,o1=header(o)
    nc=int(h1['TFIELDS']); w=int(h1['NAXIS1']); n=int(h1['NAXIS2'])
    cols={}; off=0
    size={'D':8,'E':4,'J':4,'I':2,'B':1}
    for k in range(1,nc+1):
        f=h1[f'TFORM{k}']; name=h1[f'TTYPE{k}']
        rep=int(f[:-1] or 1); t=f[-1]
        cols[name]=(off,t); off+=rep*size.get(t,1)
    def col(name):
        o,t=cols[name]; fmt={'D':'>d','E':'>f','J':'>i','I':'>h'}[t]
        return [struct.unpack_from(fmt,b,o1+r*w+o)[0] for r in range(n)]
    return col
def test(path,P,t0,dur):
    c=table(path); t=c('TIME'); q=c('QUALITY')
    out={}
    for name in ('MOM_CENTR1','MOM_CENTR2','SAP_BKG'):
        v=c(name); i_=[];o_=[]
        for ti,qi,vi in zip(t,q,v):
            if qi!=0 or not math.isfinite(ti) or not math.isfinite(vi): continue
            ph=(ti-t0+P/2)%P-P/2
            (i_ if abs(ph)<=dur/2 else o_).append(vi)
        if len(i_)<3: continue
        mo=sum(o_)/len(o_); sd=math.sqrt(sum((x-mo)**2 for x in o_)/len(o_)); mi=sum(i_)/len(i_)
        out[name]=round((mi-mo)/(sd/math.sqrt(len(i_))),1)
    return out
sig=json.loads(sys.argv[2])
for tic,P,t0,dur in sig:
    for f in sorted(glob.glob(f"{sys.argv[1]}/{tic}/*.fits")):
        print(tic, P, f.split('-')[1], test(f,P,t0,dur))
