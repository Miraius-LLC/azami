#!/bin/sh
# For disposable localhost deployments. The caller supplies an empty directory.
set -eu
cd "$1"
umask 077
openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj /CN=Azami-local-CA \
  -addext basicConstraints=critical,CA:TRUE -addext keyUsage=critical,keyCertSign \
  -keyout ca-key.pem -out ca.pem
openssl req -new -newkey rsa:2048 -nodes -subj /CN=localhost \
  -keyout key.pem -out localhost.csr
printf '%s\n' 'subjectAltName=DNS:localhost' 'basicConstraints=critical,CA:FALSE' \
  'extendedKeyUsage=serverAuth' > localhost.ext
openssl x509 -req -in localhost.csr -CA ca.pem -CAkey ca-key.pem \
  -CAcreateserial -days 1 -extfile localhost.ext -out cert.pem
