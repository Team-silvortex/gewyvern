//! Boolean rules and readback visits share VM admission, fuel and effect dispatch.
use leselang_vm::embedding::{Fuel, Host, Poll, ScalarType, ScalarValue, diagnostics};

pub const FUEL: u64 = 10_000;

pub struct Run {
    pub value: ScalarValue,
    pub effects: u32,
    pub observations: u32,
    pub fuel_remaining: u64,
}

pub struct Check {
    pub status: &'static str,
    pub effects: u32,
    pub observations: u32,
    pub fuel_remaining: u64,
}

pub struct Failure {
    pub status: &'static str,
    pub location: Option<diagnostics::SourcePosition>,
}

fn error(status: &'static str) -> Failure {
    Failure {
        status,
        location: None,
    }
}

pub fn evaluate(
    host: Host<'_>,
    source: &str,
    grant: &str,
    is_observation: fn(&str) -> bool,
) -> Result<Check, Failure> {
    let run = execute(host, source, grant, is_observation, ScalarType::Boolean, 64)?;
    let ScalarValue::Boolean(result) = run.value else {
        return Err(error("not_boolean"));
    };
    Ok(Check {
        status: if result { "passed" } else { "rejected" },
        effects: run.effects,
        observations: run.observations,
        fuel_remaining: run.fuel_remaining,
    })
}

pub fn execute(
    host: Host<'_>,
    source: &str,
    grant: &str,
    is_observation: fn(&str) -> bool,
    expected: ScalarType,
    limit: u32,
) -> Result<Run, Failure> {
    let grants = &[grant];
    let program = host.compile(source, grants).map_err(|e| Failure {
        status: "compile_error",
        location: diagnostics::compile(&e)
            .first()
            .and_then(|d| d.location(source))
            .map(|r| r.start),
    })?;
    if program.result_type() != expected {
        return Err(error(if expected == ScalarType::Boolean {
            "not_boolean"
        } else {
            "not_readback"
        }));
    }
    let unexpected = || error("execution_error");
    let mut session = host
        .start(&program, grants, Fuel::new(FUEL))
        .map_err(|_| unexpected())?;
    let mut effects = 0;
    let mut observations = 0;
    loop {
        match session.poll() {
            Ok(Poll::Request(request)) if effects < limit => {
                let observed = is_observation(request.operation());
                let permission = session.authorize(request).map_err(|_| unexpected())?;
                let receipt = session
                    .dispatch(permission)
                    .map_err(|_| error("read_failed"))?;
                session.accept(receipt).map_err(|_| unexpected())?;
                effects += 1;
                observations += u32::from(observed);
            }
            Ok(Poll::Value(value)) => {
                if observations == 0 {
                    return Err(error("no_reads"));
                }
                return Ok(Run {
                    value,
                    effects,
                    observations,
                    fuel_remaining: session.fuel_remaining(),
                });
            }
            _ => return Err(unexpected()),
        }
    }
}
