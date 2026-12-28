use super::*;

// Only these synthetic fixtures enter the interpreter inside libtest. The
// production entry point goes through self_exec and confinement first.
fn module(fields: &str, body: &str) -> Vec<u8> {
    wat::parse_str(format!(
        r#"(module {fields}
            (memory (export "memory") 2 2)
            (func (export "zerus_step_v1") (param i32 i32 i32 i32) (result i32)
               {body}))"#
    ))
    .unwrap()
}

#[test]
fn isolated_in_out_and_optional_clang_table() {
    let binary = module(
        "(table 1 1 funcref)",
        "local.get 2 local.get 0 i32.load8_u i32.store8
         local.get 2 local.get 1 i32.store offset=1
         local.get 2 local.get 3 i32.store offset=5
         i32.const 9",
    );
    assert_eq!(execute(&binary, b"x\0y").unwrap(), b"x\x03\0\0\0\0\x20\0\0");
    // Nothing persists across invocations, including module memory.
    assert_eq!(execute(&binary, b"").unwrap(), b"\0\0\0\0\0\0\x20\0\0");
}

#[test]
fn reject_imports_start_extra_exports_and_active_or_large_tables() {
    for fields in [
        r#"(import "host" "read" (func))"#,
        "(func $init) (start $init)",
        r#"(func (export "another"))"#,
        "(table 2 2 funcref)",
        "(table 1 1 funcref) (func $f) (elem (i32.const 0) $f)",
        "(func f64.const 0 drop)",
    ] {
        assert!(
            execute(&module(fields, "i32.const 1"), b"").is_err(),
            "{fields}"
        );
    }
}

#[test]
fn require_fixed_memory_and_exact_step_type() {
    for memory in ["1 1", "2", "2 3", "3 3"] {
        let binary = wat::parse_str(format!(
            r#"(module (memory (export "memory") {memory})
                (func (export "zerus_step_v1") (param i32 i32 i32 i32) (result i32) i32.const 1))"#
        ))
        .unwrap();
        assert_eq!(execute(&binary, b""), Err("abi"));
    }
    let binary = wat::parse_str(
        r#"(module (memory (export "memory") 2 2)
            (func (export "zerus_step_v1") (param i32) (result i32) i32.const 1))"#,
    )
    .unwrap();
    assert_eq!(execute(&binary, b""), Err("abi"));
}

#[test]
fn execution_budget_and_output_bound() {
    let run = |body| execute(&module("", body), b"");
    assert_eq!(run("(loop br 0) unreachable"), Err("fuel"));
    assert_eq!(run("i32.const 131072 i32.load"), Err("trap"));
    for bad in ["i32.const -1", "i32.const 0", "i32.const 8193"] {
        assert_eq!(run(bad), Err("output"));
    }
    assert_eq!(run("local.get 3").unwrap().len(), MAX_IO);
}

#[test]
fn framing_requires_exact_lengths_and_bounded_input() {
    let binary = module("", "local.get 1");
    let frame = |len: usize| {
        let mut frame = (binary.len() as u32).to_le_bytes().to_vec();
        frame.extend((len as u32).to_le_bytes());
        frame.extend(&binary);
        frame.resize(frame.len() + len, 0);
        frame
    };
    let whole = frame(MAX_IO);
    assert_eq!(receive(whole.as_slice()).unwrap().len(), MAX_IO);
    assert_eq!(receive(&whole[..whole.len() - 1]), Err("size"));
    assert_eq!(receive(frame(MAX_IO + 1).as_slice()), Err("size"));
    assert_eq!(receive(&[0; 7][..]), Err("size"));
    assert_eq!(receive(&[255; MAX_FRAME + 1][..]), Err("size"));
    assert_eq!(invoke(&[0; MAX_MODULE + 1], b""), Err("size"));
    assert_eq!(invoke(&binary, &[0; MAX_IO + 1]), Err("size"));
    assert_eq!(invoke(&binary, b""), Err("worker"));
}
