use clap::Parser;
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

    /// Command names to search for
    #[arg(required = true)]
    commands: Vec<String>,
}

fn main() {
    let cli = Cli::parse();

    let path_var = env::var("PATH").unwrap_or_default();
    let mut all_found = true;

    for command in &cli.commands {
        let matches = find_in_path(command, &path_var, cli.all);

        if matches.is_empty() {
            all_found = false;
        } else {
            for path in matches {
                println!("{}", path.display());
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
