import sys; sys.stdout.reconfigure(encoding="utf-8")
import sys,pypdfium2 as p,pikepdf,numpy as np
from PIL import Image
src,out,prev,pg,old,new,png=sys.argv[1:]; pg=int(pg)-1; k=2
def load(f,i): 
    d=p.PdfDocument(f); q=d[i]; return np.asarray(q.render(scale=k).to_pil().convert('RGB')).astype(int),q.get_textpage().get_text_range()
a,ta=load(src,pg); b,tb=load(out,pg); m,_=load(prev,0)
d=np.abs(a-b).max(2)>24; ys,xs=np.where(d)
box=(xs.min()/k,ys.min()/k,xs.max()/k,ys.max()/k) if len(xs) else None
print(f'  area cambiata (pt): {tuple(round(v) for v in box) if box else None}; "{old}" {ta.count(old)}->{tb.count(old)}; "{new}" {ta.count(new)}->{tb.count(new)}; anteprima uguale: {m.shape==b.shape and bool((np.abs(m-b).max(2)>24).sum()<50)}; qpdf: {pikepdf.open(out).check_pdf_syntax() or "ok"}')
if box:
    x0,y0,x1,y1=[int(v*k) for v in box]; c=(max(0,x0-260),max(0,y0-30),min(a.shape[1],x1+260),min(a.shape[0],y1+30))
    A=Image.fromarray(a.astype('uint8')).crop(c);B=Image.fromarray(b.astype('uint8')).crop(c); im=Image.new('RGB',(A.width,A.height*2+6),'red'); im.paste(A,(0,0)); im.paste(B,(0,A.height+6)); im.save(png)
