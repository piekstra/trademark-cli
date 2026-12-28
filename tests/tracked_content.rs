//! Nothing personal in what git tracks: fixtures hold invented numbers, and no file holds an email
//! address outside the reserved ones.

use std::process::Command;

#[test]
fn tracked_files_hold_no_real_records_or_addresses() {
    let root = env!("CARGO_MANIFEST_DIR");
    let out = Command::new("git").args(["-C", root, "ls-files"]).output();
    let Ok(out) = out else { return };
    for name in String::from_utf8_lossy(&out.stdout).lines() {
        let Ok(text) = std::fs::read_to_string(format!("{root}/{name}")) else {
            continue;
        };
        if name.starts_with("tests/fixtures/") {
            for number in text
                .split(|c: char| !c.is_ascii_digit())
                .filter(|n| n.len() == 8 || n.len() == 7)
            {
                let invented = number.starts_with("9000000")
                    || number.starts_with("700000")
                    || number == "90000010"
                    || number == "9999999";
                assert!(
                    invented,
                    "{name}: {number} is not one of the invented numbers"
                );
            }
        }
        if name == "Cargo.lock" || name == "LICENSE" {
            continue;
        }
        for word in text.split(|c: char| c.is_whitespace() || "<>\"'`()".contains(c)) {
            let Some((user, host)) = word.split_once('@') else {
                continue;
            };
            let address = !user.is_empty() && host.contains('.') && !host.contains('/');
            assert!(
                !address || host.contains("example.") || user == "git",
                "{name}: \"{word}\" looks like an email address"
            );
        }
    }
}
