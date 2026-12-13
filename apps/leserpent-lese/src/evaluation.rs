//! Both profiles use the same VM admission, fuel and receipt policy.
use leselang_vm::embedding::{Fuel, Host, Poll, ScalarType, ScalarValue, diagnostics};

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
    let grants = &[grant];
    let program = host.compile(source, grants).map_err(|e| Failure {
        status: "compile_error",
        location: diagnostics::compile(&e)
            .first()
            .and_then(|d| d.location(source))
            .map(|r| r.start),
    })?;
    if program.result_type() != ScalarType::Boolean {
        return Err(error("not_boolean"));
    }
    let unexpected = || error("execution_error");
    let mut session = host
        .start(&program, grants, Fuel::new(10_000))
        .map_err(|_| unexpected())?;
    let mut effects = 0;
    let mut observations = 0;
    loop {
        match session.poll() {
            Ok(Poll::Request(request)) if effects < 64 => {
                let observed = is_observation(request.operation());
                let permission = session.authorize(request).map_err(|_| unexpected())?;
                let receipt = session
                    .dispatch(permission)
                    .map_err(|_| error("read_failed"))?;
                session.accept(receipt).map_err(|_| unexpected())?;
                effects += 1;
                observations += u32::from(observed);
            }
            Ok(Poll::Value(ScalarValue::Boolean(result))) => {
                if observations == 0 {
                    return Err(error("no_reads"));
                }
                return Ok(Check {
                    status: if result { "passed" } else { "rejected" },
                    effects,
                    observations,
                    fuel_remaining: session.fuel_remaining(),
                });
            }
            _ => return Err(unexpected()),
        }
    }
}
