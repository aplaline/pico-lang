# Test certificates

For the HTTPS tests (`https.pi`, `mtls.pi`); never trusted outside them.

- `ca.pem`, `server.pem`, `server-key.pem`: a test CA and the server certificate it signed
  (`localhost`, `127.0.0.1`).
- `client-ca.pem`, `client.pem`, `client-key.pem`: a CA for client certificates and one client
  certificate it signed (EC P-256, valid for 100 years, #68). The CA's private key was discarded
  after signing.
- `other.pem`, `other-key.pem`: a self-signed certificate no test CA signed.
