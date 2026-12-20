#!/usr/bin/env python3
"""Gera o pacote de CAs raiz embutido no kernel (kernel/assets/certs/*.der).

Converte uma lista curada de raízes do armazenamento do sistema
(/etc/ssl/certs, pacote ca-certificates) para DER e gera
kernel/src/net/ca_roots.rs com os `include_bytes!`.

Uso: python3 scripts/gen_ca_bundle.py [--certs-dir /etc/ssl/certs]
"""
import argparse, base64, hashlib, pathlib, re, sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT_DIR = ROOT / "kernel" / "assets" / "certs"
OUT_RS = ROOT / "kernel" / "src" / "net" / "ca_roots.rs"

# Raízes que cobrem a grande maioria dos sites HTTPS (Let's Encrypt, Sectigo/GitHub,
# DigiCert, Google, Amazon/AWS, GlobalSign, Microsoft, GoDaddy/Starfield).
ROOTS = [
    "ISRG_Root_X1", "ISRG_Root_X2",
    "USERTrust_ECC_Certification_Authority", "USERTrust_RSA_Certification_Authority",
    "DigiCert_Global_Root_G2", "DigiCert_Global_Root_G3",
    "GTS_Root_R1", "GTS_Root_R3", "GTS_Root_R4",
    "Amazon_Root_CA_1", "Amazon_Root_CA_3",
    "GlobalSign_Root_CA_-_R3", "GlobalSign_ECC_Root_CA_-_R5",
    "Microsoft_RSA_Root_Certificate_Authority_2017", "Microsoft_ECC_Root_Certificate_Authority_2017",
    "Go_Daddy_Root_Certificate_Authority_-_G2", "Starfield_Root_Certificate_Authority_-_G2",
]

def pem_to_der(text):
    m = re.search(r"-----BEGIN CERTIFICATE-----(.+?)-----END CERTIFICATE-----", text, re.S)
    if not m:
        raise ValueError("PEM sem certificado")
    return base64.b64decode("".join(m.group(1).split()))

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--certs-dir", default="/etc/ssl/certs")
    args = ap.parse_args()
    src = pathlib.Path(args.certs_dir)
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    entries = []
    for name in ROOTS:
        pem = src / f"{name}.pem"
        if not pem.exists():
            print(f"[ca] AUSENTE: {pem}", file=sys.stderr)
            sys.exit(1)
        der = pem_to_der(pem.read_text())
        fname = re.sub(r"[^A-Za-z0-9]+", "_", name).strip("_").lower() + ".der"
        (OUT_DIR / fname).write_bytes(der)
        entries.append((name, fname, hashlib.sha256(der).hexdigest()))
        print(f"[ca] {name}: {len(der)} bytes sha256={entries[-1][2][:16]}...")
    lines = [
        "//! Raízes confiáveis embutidas — GERADO por scripts/gen_ca_bundle.py, não edite à mão.",
        "",
        "pub static ROOTS: &[&[u8]] = &[",
    ]
    for name, fname, digest in entries:
        lines.append(f"    // {name} (sha256 {digest})")
        lines.append(f'    include_bytes!("../../assets/certs/{fname}"),')
    lines.append("];")
    OUT_RS.write_text("\n".join(lines) + "\n")
    print(f"[ca] {len(entries)} raízes -> {OUT_RS.relative_to(ROOT)}")

if __name__ == "__main__":
    main()
