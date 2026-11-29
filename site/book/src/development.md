## Development

### Prerequisites

- Rust 1.96 (pinned in `rust-toolchain.toml`)
- SQLite 3

### Building

```bash
cargo build
```

### Running Tests

```bash
cargo test
```

### Running the CLI

```bash
cargo run --bin putio-sync -- --help
```

### Docs

The manual is the mdBook under `site/book/src`, one file per page; `site/tools/build.sh`
builds it. The [config reference](config-reference.md) page is generated from the config
structs and their doc comments. After changing a setting, rewrite it:

```bash
make config-reference
```

`cargo test` fails while that page is out of date.
