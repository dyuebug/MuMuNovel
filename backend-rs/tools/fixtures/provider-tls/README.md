# Public localhost TLS test fixture

These certificates and the server private key are intentionally public test data.
They are never used by the production application or installed in the OS trust
store. The CA private key was not retained.

- `ca.pem`: root used only by an explicitly configured reqwest test client.
- `server.pem`: server certificate with SANs `localhost` and `127.0.0.1`.
- `server-key.pem`: public fixture key for the loopback-only Python TLS server.

The certificates are valid from 2020-01-01 through 2040-01-01. Regenerate them
together before expiry; the negative test must still reject the server without
the explicitly added root. Tests require Python's standard library only.
