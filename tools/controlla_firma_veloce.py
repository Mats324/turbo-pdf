import sys; sys.stdout.reconfigure(encoding="utf-8")
import sys,logging,pikepdf; logging.disable(50)
from pyhanko.pdf_utils.reader import PdfFileReader
from pyhanko.sign.validation import validate_pdf_signature
f=sys.argv[1]; s=PdfFileReader(open(f,'rb'),strict=False).embedded_signatures[0]; v=validate_pdf_signature(s,skip_diff=True)
print(f,'intatta',v.intact,'valida',v.valid,'copertura',v.coverage.name,flush=True); print(f,'qpdf',pikepdf.open(f).check_pdf_syntax() or 'ok')
