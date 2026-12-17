#!/bin/sh
# Create or verify a persistent local Code Signing certificate in the login
# keychain so locally built PopBar.app updates keep a stable Designated
# Requirement and macOS Accessibility (TCC) trust across restarts and rebuilds.
set -eu

CN="${1:-PopBar Local Code Signing}"
KEYCHAIN="$HOME/Library/Keychains/login.keychain-db"

# Check if a usable code-signing identity with this CN already exists.
if security find-identity -v -p codesigning "$KEYCHAIN" 2>/dev/null | grep -Fq "\"$CN\""; then
    echo "$CN"
    exit 0
fi

# Also check whether the certificate already exists in the keychain even if not
# yet trusted for general codeSigning policy (codesign can still sign with it).
if security find-certificate -a -c "$CN" "$KEYCHAIN" >/dev/null 2>&1; then
    HASH=$(security find-certificate -a -c "$CN" -Z "$KEYCHAIN" 2>/dev/null | awk '/SHA-1 hash:/{print $3; exit}')
    if [ -n "${HASH:-}" ] && security find-identity -p codesigning "$KEYCHAIN" 2>/dev/null | grep -Fq "$HASH"; then
        echo "$CN"
        exit 0
    fi
fi

TMP=$(mktemp -d "${TMPDIR:-/tmp}/popbar-cert.XXXXXX")
trap 'rm -rf "$TMP"' EXIT

cat > "$TMP/cert.cnf" <<EOF
[ req ]
distinguished_name = dn
x509_extensions = v3_codesign
prompt = no

[ dn ]
CN = $CN

[ v3_codesign ]
basicConstraints = critical, CA:FALSE
keyUsage = critical, digitalSignature
extendedKeyUsage = critical, codeSigning
subjectKeyIdentifier = hash
EOF

openssl req -x509 -newkey rsa:2048 -nodes \
    -keyout "$TMP/key.pem" \
    -out "$TMP/cert.pem" \
    -days 3650 \
    -config "$TMP/cert.cnf" \
    -extensions v3_codesign >/dev/null 2>&1

PASS="popbar-local-import-$$"
if ! openssl pkcs12 -export -legacy \
    -inkey "$TMP/key.pem" \
    -in "$TMP/cert.pem" \
    -out "$TMP/cert.p12" \
    -name "$CN" \
    -passout "pass:$PASS" >/dev/null 2>&1; then
    openssl pkcs12 -export \
        -inkey "$TMP/key.pem" \
        -in "$TMP/cert.pem" \
        -out "$TMP/cert.p12" \
        -name "$CN" \
        -passout "pass:$PASS" >/dev/null 2>&1
fi

security import "$TMP/cert.p12" -k "$KEYCHAIN" -P "$PASS" -T /usr/bin/codesign -A >/dev/null

# Mark trusted for Code Signing in the user's trust settings (best-effort;
# may require GUI prompt on some macOS releases, in which case signing by CN
# still works with explicit --requirements).
security add-trusted-cert -p codeSign -k "$KEYCHAIN" "$TMP/cert.pem" >/dev/null 2>&1 || true

echo "$CN"
