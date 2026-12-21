/// Integration tests: assemble test files and compare with expected output.
/// Mirrors py/test.py::expect_assemble().
use std::path::{Path, PathBuf};
use std::process::Command;

fn project_root() -> PathBuf {
    // hcxasm-rs/ is the workspace root; test files live two dirs up in py/test_files/
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()  // hcxasm-rs/
        .unwrap()
        .parent()  // project root (hcxasm/)
        .unwrap()
        .to_path_buf()
}

fn hcxasm_bin() -> PathBuf {
    // Use the binary built by cargo in the workspace target directory
    let mut p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf();
    p.push("target/debug/hcxasm");
    p
}

fn expect_assemble(input_rel: &str, expected_rel: &str, format: &str, arch: &str) {
    let root = project_root();
    let input = root.join(input_rel);
    let expected = root.join(expected_rel);

    let tmpdir = tempfile::tempdir().expect("tmpdir");
    let outfile = tmpdir.path().join("output.hex");

    let status = Command::new(hcxasm_bin())
        .args([
            input.to_str().unwrap(),
            "--output",
            outfile.to_str().unwrap(),
            "--format",
            format,
            "--architecture",
            arch,
        ])
        .status()
        .expect("failed to run hcxasm");

    assert!(
        status.success(),
        "hcxasm failed for {}",
        input_rel
    );

    let expected_bytes = std::fs::read(&expected)
        .unwrap_or_else(|_| panic!("Cannot read expected file: {}", expected.display()));
    let output_bytes = std::fs::read(&outfile)
        .unwrap_or_else(|_| panic!("Cannot read output file"));

    assert_eq!(
        expected_bytes, output_bytes,
        "Output mismatch for {} (format={})\nExpected:\n{}\nGot:\n{}",
        input_rel,
        format,
        String::from_utf8_lossy(&expected_bytes),
        String::from_utf8_lossy(&output_bytes),
    );
}

#[test]
fn test_alltest() {
    expect_assemble(
        "py/test_files/alltest.asm",
        "py/test_files/alltest.hex",
        "ihex",
        "HC4",
    );
}

#[test]
fn test_countlcd() {
    expect_assemble(
        "py/test_files/countlcd.asm",
        "py/test_files/countlcd.hex",
        "ihex",
        "HC4",
    );
}

#[test]
fn test_dice4e() {
    expect_assemble(
        "py/test_files/dice4e.asm",
        "py/test_files/dice4e.hex",
        "ihex",
        "HC4E",
    );
}

#[test]
fn test_macrotest() {
    expect_assemble(
        "py/test_files/macrotest.asm",
        "py/test_files/macrotest.hex",
        "vhex",
        "HC4",
    );
}

#[test]
fn test_inctest() {
    expect_assemble(
        "py/test_files/inctest.asm",
        "py/test_files/inctest.hex",
        "vhex",
        "HC4E",
    );
}
