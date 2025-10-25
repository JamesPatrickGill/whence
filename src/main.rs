use clap::Parser;
use std::collections::HashSet;
use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(name = "whence")]
#[command(about = "Locate commands in PATH", long_about = None)]
struct Cli {
    /// Show all matches in PATH instead of just the first
    #[arg(short, long)]
    all: bool,

    /// Show symlink targets with full resolved paths
    #[arg(short = 'L', long)]
    symlinks: bool,

    /// Remove duplicate paths from results
    #[arg(short, long)]
    unique: bool,

    /// Command names to search for
    #[arg(required = true)]
    commands: Vec<String>,
}

fn main() {
    let cli = Cli::parse();

    let path_var = env::var("PATH").unwrap_or_default();
    let mut all_found = true;

    for command in &cli.commands {
        let mut matches = find_in_path(command, &path_var, cli.all);

        // Deduplicate if requested
        if cli.unique {
            matches = deduplicate_paths(matches);
        }

        if matches.is_empty() {
            all_found = false;
        } else {
            for path in matches {
                if cli.symlinks {
                    print_with_symlink_info(&path);
                } else {
                    println!("{}", path.display());
                }
            }
        }
    }

    if !all_found {
        std::process::exit(1);
    }
}

/// Search for a command in PATH
///
/// Returns all matching executable paths if `find_all` is true,
/// otherwise returns only the first match.
fn find_in_path(command: &str, path_var: &str, find_all: bool) -> Vec<PathBuf> {
    let mut results = Vec::new();

    for dir in parse_path(path_var) {
        let candidate = dir.join(command);

        if is_executable(&candidate) {
            results.push(candidate);
            if !find_all {
                break;
            }
        }
    }

    results
}

/// Parse PATH variable into individual directory paths
///
/// Handles edge cases:
/// - Empty components represent current directory (".")
/// - Whitespace-only components are treated as empty
fn parse_path(path_var: &str) -> Vec<PathBuf> {
    path_var
        .split(':')
        .map(|s| {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                PathBuf::from(".")
            } else {
                PathBuf::from(trimmed)
            }
        })
        .collect()
}

/// Check if a path exists and is executable
///
/// Returns true if:
/// - The file exists
/// - It's a regular file (not a directory)
/// - The user has execute permission
fn is_executable(path: &Path) -> bool {
    if let Ok(metadata) = fs::metadata(path) {
        if !metadata.is_file() {
            return false;
        }

        let permissions = metadata.permissions();
        let mode = permissions.mode();

        // Check if any execute bit is set (user, group, or other)
        (mode & 0o111) != 0
    } else {
        false
    }
}

/// Remove duplicate paths while preserving order
///
/// Returns a new vector with only unique paths, maintaining the order
/// of first occurrence.
fn deduplicate_paths(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut result = Vec::new();

    for path in paths {
        if seen.insert(path.clone()) {
            result.push(path);
        }
    }

    result
}

/// Print a path with symlink information if it's a symlink
///
/// Shows the symlink target as an absolute path:
/// /path/to/link -> /absolute/path/to/target
fn print_with_symlink_info(path: &Path) {
    // Use symlink_metadata to check if it's a symlink without following it
    if let Ok(metadata) = fs::symlink_metadata(path) {
        if metadata.is_symlink() {
            // Read the link target
            if let Ok(target) = fs::read_link(path) {
                // Resolve to absolute path
                let absolute_target = if target.is_absolute() {
                    target
                } else {
                    // Resolve relative symlink against parent directory
                    if let Some(parent) = path.parent() {
                        parent.join(&target)
                            .canonicalize()
                            .unwrap_or(parent.join(target))
                    } else {
                        target
                    }
                };
                println!("{} -> {}", path.display(), absolute_target.display());
                return;
            }
        }
    }

    // If not a symlink or error reading, just print the path
    println!("{}", path.display());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_path_basic() {
        let path = "/usr/bin:/usr/local/bin:/bin";
        let dirs = parse_path(path);
        assert_eq!(dirs.len(), 3);
        assert_eq!(dirs[0], PathBuf::from("/usr/bin"));
        assert_eq!(dirs[1], PathBuf::from("/usr/local/bin"));
        assert_eq!(dirs[2], PathBuf::from("/bin"));
    }

    #[test]
    fn test_parse_path_empty_component() {
        let path = "/usr/bin::/bin";
        let dirs = parse_path(path);
        assert_eq!(dirs.len(), 3);
        assert_eq!(dirs[0], PathBuf::from("/usr/bin"));
        assert_eq!(dirs[1], PathBuf::from("."));
        assert_eq!(dirs[2], PathBuf::from("/bin"));
    }

    #[test]
    fn test_parse_path_leading_colon() {
        let path = ":/usr/bin";
        let dirs = parse_path(path);
        assert_eq!(dirs.len(), 2);
        assert_eq!(dirs[0], PathBuf::from("."));
        assert_eq!(dirs[1], PathBuf::from("/usr/bin"));
    }

    #[test]
    fn test_parse_path_trailing_colon() {
        let path = "/usr/bin:";
        let dirs = parse_path(path);
        assert_eq!(dirs.len(), 2);
        assert_eq!(dirs[0], PathBuf::from("/usr/bin"));
        assert_eq!(dirs[1], PathBuf::from("."));
    }

    #[test]
    fn test_parse_path_empty() {
        let path = "";
        let dirs = parse_path(path);
        assert_eq!(dirs.len(), 1);
        assert_eq!(dirs[0], PathBuf::from("."));
    }

    #[test]
    fn test_find_in_path_finds_common_commands() {
        let path_var = env::var("PATH").unwrap_or_default();

        // Test with a command that should exist on most systems
        let results = find_in_path("sh", &path_var, false);
        assert!(!results.is_empty(), "sh should be found in PATH");
        assert!(results[0].ends_with("sh"));
    }

    #[test]
    fn test_find_in_path_nonexistent() {
        let path_var = "/usr/bin:/bin";
        let results = find_in_path("nonexistent_command_xyz", &path_var, false);
        assert!(results.is_empty());
    }

    #[test]
    fn test_find_in_path_all_flag() {
        let path_var = env::var("PATH").unwrap_or_default();

        // Find all instances of a common command
        let results_all = find_in_path("sh", &path_var, true);
        let results_first = find_in_path("sh", &path_var, false);

        assert!(!results_first.is_empty());
        assert_eq!(results_first.len(), 1);
        assert!(results_all.len() >= results_first.len());
    }
}
