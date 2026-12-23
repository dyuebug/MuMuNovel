# Rust error handling

## Ownership

- Represent expected business failures with the smallest useful domain error. Keep authentication, resource ownership, stale writes, validation, cancellation and provider failures distinguishable.
- Preserve source details for diagnosis only where safe. Map errors once at the HTTP or SSE boundary. Reuse existing mappings when status, payload and disclosure rules match.
- Check the [batch route mapper](../../../backend-rs/src/api/chapters/batch_generation.rs) before changing access or missing-task behavior. Preserve indistinguishable missing and inaccessible resources where required by an endpoint.
- For streaming failures after headers, preserve the existing terminal event contract. Verify that retries cannot commit twice and that listeners stop on terminal events.

## Verification

Check missing input, invalid data, denied access, dependency failure, stale version, cancellation and successful recovery where applicable. Assert the response status, JSON fields, emitted events and absence of unintended writes. Preserve endpoint-specific error semantics.

The [health routes](../../../backend-rs/src/api/system/health.rs) return 503 for a failed readiness evaluation. Keep runtime and release readiness distinct. Do not expose raw SQL, provider payloads, tokens or credentials to the caller.
