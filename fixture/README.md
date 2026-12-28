# AFTERMATH Local Fixture Image

Builds the minimal `aftermath-fixture:local` container image (`FROM scratch`) containing only the deterministic static `/fixture/probe` binary.

```sh
docker build -t aftermath-fixture:local fixture/
```

The image contains no shell, no package manager, no network tools, and runs as UID/GID `65534:65534`.
Verify its local immutable digest:

```sh
docker image inspect --format '{{.Id}}' aftermath-fixture:local
```

Then run real container integration tests:

```sh
cargo test --features docker-tests -- --ignored
```
