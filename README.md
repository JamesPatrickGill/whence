# whence

A Rust implementation of the Unix `which` command that locates executables in PATH.

## Installation

```bash
cargo install --path .
```

This installs both `whence` and `wnc` (abbreviation) commands.

## Usage

Find first match:
```bash
whence cargo
# /Users/username/.cargo/bin/cargo
```

Find all matches with `-a/--all`:
```bash
whence -a python3
# /opt/homebrew/bin/python3
# /usr/bin/python3
```

Search multiple commands:
```bash
whence git cargo rustc
# /usr/bin/git
# /Users/username/.cargo/bin/cargo
# /Users/username/.cargo/bin/rustc
```

## Features

- Searches PATH environment variable for executables
- Verifies files are actually executable (not just present)
- Handles edge cases like empty PATH components (represents current directory)
- Returns proper exit codes (0 if all found, 1 if any not found)
- Support for both `whence` and `wnc` commands

## Development

Run tests:
```bash
cargo test
```

Build release:
```bash
cargo build --release
```

## Implementation Details

- **Path parsing**: Correctly handles empty PATH components as current directory
- **Executable checking**: Uses Unix permissions to verify execute bits
- **Exit codes**: Returns 0 only if all requested commands are found
- **Testing**: Comprehensive unit tests for path parsing and search logic
