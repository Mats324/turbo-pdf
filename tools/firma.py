import sys; sys.stdout.reconfigure(encoding="utf-8")
# Certificato di prova e firma PAdES dei PDF del corpus. Uso: sign.py <cartella>
import sys,datetime,pathlib
from cryptography import x509
from cryptography.x509.oid import NameOID
from cryptography.hazmat.primitives import hashes,serialization
from cryptography.hazmat.primitives.asymmetric import rsa
from cryptography.hazmat.primitives.serialization import pkcs12
from pyhanko.sign import signers,fields
from pyhanko.pdf_utils.incremental_writer import IncrementalPdfFileWriter
d=pathlib.Path(sys.argv[1]); k=rsa.generate_private_key(65537,2048)
n=x509.Name([x509.NameAttribute(NameOID.COMMON_NAME,'turboPDF prova, non valido')]); now=datetime.datetime.now(datetime.timezone.utc)
c=(x509.CertificateBuilder().subject_name(n).issuer_name(n).public_key(k.public_key()).serial_number(1).not_valid_before(now-datetime.timedelta(days=1)).not_valid_after(now+datetime.timedelta(days=365))
 .add_extension(x509.BasicConstraints(True,None),True).add_extension(x509.KeyUsage(True,True,False,False,False,True,True,False,False),True).sign(k,hashes.SHA256()))
(d/'cert.pem').write_bytes(c.public_bytes(serialization.Encoding.PEM))
(d/'t.p12').write_bytes(pkcs12.serialize_key_and_certificates(b't',k,c,None,serialization.NoEncryption()))
s=signers.SimpleSigner.load_pkcs12(str(d/'t.p12'))
for src in ['arxiv','nist80053','irs1040','fips197']:
  for tag,md in [('',None),('_cert1',fields.MDPPerm.NO_CHANGES),('_cert3',fields.MDPPerm.ANNOTATE)]:
    if tag and src!='arxiv': continue
    with open(d/f'{src}.pdf','rb') as f:
        w=IncrementalPdfFileWriter(f,strict=False)
        m=signers.PdfSignatureMetadata(field_name='Firma1',certify=bool(md),**({'docmdp_permissions':md} if md else {}))
        with open(d/f'{src}_signed{tag}.pdf','wb') as o: signers.sign_pdf(w,m,signer=s,output=o)
    print(src+tag,'firmato')
