import sys; sys.stdout.reconfigure(encoding="utf-8")
import sys,glob,pikepdf,logging
logging.disable(50)
from pyhanko.pdf_utils.reader import PdfFileReader
from pyhanko.sign.validation import validate_pdf_signature
from pyhanko_certvalidator import ValidationContext
from pyhanko.keys import load_cert_from_pemder
vc=ValidationContext(trust_roots=[load_cert_from_pemder('cert.pem')])
for f in sys.argv[1:]:
    try:
        r=PdfFileReader(open(f,'rb'),strict=False); s=r.embedded_signatures[0]; v=validate_pdf_signature(s,vc)
        print(f,'intatta',v.intact,'valida',v.valid,'modifiche:',v.modification_level and v.modification_level.name,'docmdp_ok',v.docmdp_ok,'complessivo',v.bottom_line)
    except Exception as e: print(f,'ERRORE',type(e).__name__,str(e)[:120])
    try:
        p=pikepdf.open(f); print('    qpdf:',p.check_pdf_syntax() or 'nessun problema','| annotazioni p1:',len(p.pages[0].get('/Annots',[])))
    except Exception as e: print('    qpdf ERRORE',str(e)[:120])
