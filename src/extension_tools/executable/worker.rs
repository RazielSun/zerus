//! Fresh hgs worker. The only input is the module followed by two little-endian u16s.
//! No path, session state, source catalog, external service or renderer is involved.
use super::{host::check_digest, issue, Counts, Result, EXPORT, MAX_BYTES};
use std::io::{self, Read};
use wasmi::{
    CompilationMode, Config, EnforcedLimits, Engine, Instance, Module, Store, StoreLimitsBuilder,
    TrapCode,
};

use super::super::worker_limits as limits;

pub(super) fn receive(digest: &str, validate_only: bool) -> Result<String> {
    super::package::admit_module(digest)?;
    let bad = || issue("worker", "Invalid aggregate worker request.");
    limits::apply().map_err(|_| bad())?;
    let mut bytes = Vec::new();
    io::stdin()
        .lock()
        .take(MAX_BYTES as u64 + 5)
        .read_to_end(&mut bytes)
        .map_err(|_| bad())?;
    if !(12..=MAX_BYTES + 4).contains(&bytes.len()) {
        return Err(bad());
    }
    let (binary, counts) = bytes.split_at(bytes.len() - 4);
    check_digest(binary, digest)?;
    let counts = Counts::new(
        u16::from_le_bytes([counts[0], counts[1]]),
        u16::from_le_bytes([counts[2], counts[3]]),
    )?;
    let module_error = || issue("module", "Invalid WebAssembly.");
    let abi_error = || issue("abi", "Wrong metric interface.");
    let mut config = Config::default();
    config
        .allow_start_fn(false)
        .floats(false)
        .wasm_tail_call(false)
        .wasm_multi_memory(false)
        .wasm_multi_value(false)
        .wasm_bulk_memory(false)
        .wasm_reference_types(false)
        .ignore_custom_sections(true)
        .enforced_limits(EnforcedLimits::strict())
        .compilation_mode(CompilationMode::Eager)
        .set_min_stack_height(1024)
        .set_max_stack_height(16 * 1024)
        .set_max_recursion_depth(32)
        .consume_fuel(true);
    let engine = Engine::new(&config);
    let module = Module::new(&engine, binary).map_err(|_| module_error())?;
    if module.imports().next().is_some() || module.exports().count() != 1 {
        return Err(abi_error());
    }
    let limits = StoreLimitsBuilder::new()
        .instances(1)
        .memories(0)
        .tables(0)
        .trap_on_grow_failure(true)
        .build();
    let mut store = Store::new(&engine, limits);
    store.limiter(|limits| limits);
    store.set_fuel(20_000).map_err(|_| bad())?;
    let instance = Instance::new(&mut store, &module, &[]).map_err(|_| module_error())?;
    let summarize = instance
        .get_typed_func::<(i32, i32), i32>(&store, EXPORT)
        .map_err(|_| abi_error())?;
    // Compilation and instantiation are isolated too. No guest start function
    // is allowed, and a package review never calls its exported function.
    if validate_only {
        return Ok("ok".to_owned());
    }
    let value = summarize
        .call(&mut store, (i32::from(counts.0), i32::from(counts.1)))
        .map_err(|e| {
            if e.as_trap_code() == Some(TrapCode::OutOfFuel) {
                issue("fuel", "Budget exhausted.")
            } else {
                issue("trap", "Execution failed.")
            }
        })?;
    counts.result(value)?;
    Ok(value.to_string())
}
