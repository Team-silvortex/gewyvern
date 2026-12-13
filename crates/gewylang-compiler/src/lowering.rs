use crate::{
    CanonicalAssignment, CanonicalAssignmentValue, LocatedSemanticValue, ProgramRuleInput,
    ReasonRuleInput, RuleScope, SemanticHost,
};
use gewylang_syntax::{
    MAX_GEWYLANG_EXPANDED_VALUE_BYTES, MAX_GEWYLANG_EXPANSION_STEPS,
    MAX_GEWYLANG_FUNCTION_EXPANSION_DEPTH, PipelineCall, PipelineFunction, PipelineModule,
    PipelineUseCall, SyntaxError, format_pipeline_function_signature, is_pipeline_identifier,
    looks_like_pipeline_keyword_arg, parse_pipeline_literal, parse_pipeline_literal_cow,
    parse_pipeline_single_arg, parse_pipeline_use_call, pipeline_available_steps_message,
    pipeline_declared_functions_message, pipeline_declared_params_message, pipeline_rule_field,
    pipeline_rule_positionals, pipeline_unknown_placeholder_message,
};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Eq, PartialEq)]
struct PipelineKeywordArg<'a> {
    value: std::borrow::Cow<'a, str>,
    value_column: usize,
}

struct LoweringContext<'a, H: SemanticHost> {
    module: &'a PipelineModule,
    host: &'a H,
}

#[derive(Default)]
struct ExpansionState {
    steps: usize,
    completion_index: Option<usize>,
    branch: Option<(usize, usize, gewylang_syntax::BranchBuilder)>,
    timing_line: Option<usize>,
    use_stack: Vec<String>,
}

impl ExpansionState {
    fn consume(&mut self, line_no: usize) -> Result<(), SyntaxError> {
        if self.steps >= MAX_GEWYLANG_EXPANSION_STEPS {
            return Err(SyntaxError::InvalidValue(format!(
                "pipeline expansion exceeds {MAX_GEWYLANG_EXPANSION_STEPS} semantic calls"
            ))
            .at_line(line_no));
        }
        self.steps += 1;
        Ok(())
    }
}

pub fn lower_pipeline_module<H: SemanticHost>(
    module: &PipelineModule,
    host: &H,
    allow_template_head: bool,
) -> Result<Vec<CanonicalAssignment<H>>, SyntaxError> {
    let mut output = Vec::new();
    if let Some(template) = &module.template {
        output.push(CanonicalAssignment::new(
            CanonicalAssignmentValue::Template(
                parse_pipeline_single_arg(&template.args, "template")
                    .map_err(|err| err.at_line(template.line_no))?,
            ),
            template.line_no,
        ));
    } else if allow_template_head {
        return Err(SyntaxError::InvalidValue(
            "pipeline DSL must start with template(...) or template :name".into(),
        ));
    }

    let context = LoweringContext { module, host };
    let mut expansion = ExpansionState::default();
    lower_pipeline_calls(
        &module.body,
        &context,
        &mut output,
        allow_template_head,
        &mut expansion,
        &BTreeMap::new(),
        "entry pipeline",
    )?;
    if let Some((index, line, builder)) = expansion.branch {
        let plan = builder
            .finish()
            .map_err(|message| SyntaxError::InvalidValue(message.into()).at_line(line))?;
        output.insert(
            index,
            CanonicalAssignment::new(
                CanonicalAssignmentValue::Completion(gewylang_syntax::Completion::Branch(plan)),
                line,
            ),
        );
    }
    if expansion.completion_index.is_none()
        && let Some(line) = expansion.timing_line
    {
        return Err(SyntaxError::InvalidValue(
            "timing requires a sequence, transaction or branch".into(),
        )
        .at_line(line));
    }
    // Check after expansion: timing and reply may be declared in either order.
    if let Some(assignment) = expansion.completion_index.and_then(|i| output.get(i))
        && let CanonicalAssignmentValue::Completion(gewylang_syntax::Completion::Transaction(plan)) =
            &assignment.value
    {
        let timeout = output.iter().find_map(|a| match a.value {
            CanonicalAssignmentValue::Timing(ms) => Some(ms),
            _ => None,
        });
        plan.validate_timing(timeout).map_err(|message| {
            SyntaxError::InvalidValue(message.into()).at_line(assignment.line_no)
        })?;
    }
    Ok(output)
}

fn lower_pipeline_calls<H: SemanticHost>(
    calls: &[PipelineCall],
    context: &LoweringContext<'_, H>,
    output: &mut Vec<CanonicalAssignment<H>>,
    allow_template_head: bool,
    expansion: &mut ExpansionState,
    bindings: &BTreeMap<String, String>,
    scope_context: &str,
) -> Result<(), SyntaxError> {
    for call in calls {
        lower_pipeline_call(
            call,
            context,
            output,
            allow_template_head,
            expansion,
            bindings,
            scope_context,
        )?;
    }
    Ok(())
}

fn lower_pipeline_call<H: SemanticHost>(
    call: &PipelineCall,
    context: &LoweringContext<'_, H>,
    output: &mut Vec<CanonicalAssignment<H>>,
    allow_template_head: bool,
    expansion: &mut ExpansionState,
    bindings: &BTreeMap<String, String>,
    scope_context: &str,
) -> Result<(), SyntaxError> {
    let line_no = call.line_no;
    let column_no = call.column_no;
    expansion.consume(line_no)?;
    let resolved_args = if call.args.iter().any(|arg| arg.contains('$')) {
        let call_context = format!("{} while expanding {}", call.name, scope_context);
        Some(
            call.args
                .iter()
                .map(|arg| substitute_pipeline_arg(arg, bindings, &call_context))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|err| err.reanchor_line_column(line_no, column_no))?,
        )
    } else {
        None
    };
    let args = resolved_args.as_deref().unwrap_or(&call.args);
    match call.name.as_str() {
        "template" => {
            if !allow_template_head {
                return Err(SyntaxError::InvalidValue(
                    "pipeline DSL supports exactly one template head".into(),
                )
                .at_line(line_no));
            }
            output.push(CanonicalAssignment::new(
                CanonicalAssignmentValue::Template(
                    parse_pipeline_single_arg(args, "template")
                        .map_err(|err| err.reanchor_line_column(line_no, column_no))?,
                ),
                line_no,
            ));
        }
        "use" => {
            let use_call = parse_pipeline_use_call(args)
                .map_err(|err| err.reanchor_line_column(line_no, column_no))?;
            let function_name = use_call.function_name.clone();
            if expansion.use_stack.contains(&function_name) {
                return Err(SyntaxError::InvalidValue(format!(
                    "pipeline use cycle detected at function '{function_name}'"
                ))
                .at_line(line_no));
            }
            if expansion.use_stack.len() >= MAX_GEWYLANG_FUNCTION_EXPANSION_DEPTH {
                return Err(SyntaxError::InvalidValue(format!(
                    "pipeline function expansion depth exceeds {MAX_GEWYLANG_FUNCTION_EXPANSION_DEPTH}"
                ))
                .at_line(line_no));
            }
            let function = context
                .module
                .functions
                .get(&function_name)
                .ok_or_else(|| {
                    let declared = context.module.functions.keys().cloned().collect::<Vec<_>>();
                    SyntaxError::InvalidValue(format!(
                        "unknown pipeline function '{function_name}'. {}",
                        pipeline_declared_functions_message(&declared)
                    ))
                    .at_line(line_no)
                })?;
            let mut function_bindings =
                build_pipeline_function_bindings(context.host, function, &use_call)
                    .map_err(|err| err.reanchor_line_column(line_no, column_no))?;
            let function_signature =
                format_pipeline_function_signature(&function_name, &function.params);
            for binding in &function.local_bindings {
                let binding_context =
                    format!("local binding '{}' in {function_signature}", binding.name);
                let resolved =
                    substitute_pipeline_arg(&binding.value, &function_bindings, &binding_context)
                        .map_err(|err| err.reanchor_line_column(line_no, column_no))?;
                function_bindings.insert(
                    binding.name.clone(),
                    parse_pipeline_literal(&resolved)
                        .map_err(|err| err.reanchor_line_column(line_no, column_no))?,
                );
            }
            expansion.use_stack.push(function_name.clone());
            lower_pipeline_calls(
                &function.body,
                context,
                output,
                false,
                expansion,
                &function_bindings,
                &function_signature,
            )?;
            expansion.use_stack.pop();
        }
        "include" => {
            return Err(SyntaxError::InvalidValue(
                "pipeline include() should be resolved before lowering".into(),
            )
            .at_line(line_no));
        }
        "window" => lower_pipeline_window(
            context.host,
            args,
            &call.arg_columns,
            column_no,
            line_no,
            output,
        )
        .map_err(|err| err.at_line(line_no))?,
        "reason" => {
            let id = parse_pipeline_single_arg(args, "reason")
                .map_err(|err| err.reanchor_line_column(line_no, column_no))?;
            let profile = context.host.parse_reason_profile(&id).map_err(|err| {
                err.at_line_column(
                    line_no,
                    call.arg_columns.first().copied().or(Some(column_no)),
                )
            })?;
            output.push(CanonicalAssignment::new(
                CanonicalAssignmentValue::Reason(profile),
                line_no,
            ));
        }
        "reason_model" => output.push(CanonicalAssignment::new(
            CanonicalAssignmentValue::ReasonModel(
                parse_pipeline_single_arg(args, "reason_model")
                    .map_err(|err| err.reanchor_line_column(line_no, column_no))?,
            ),
            line_no,
        )),
        "fragment" => output.push(CanonicalAssignment::new(
            CanonicalAssignmentValue::Fragment(
                parse_pipeline_single_arg(args, "fragment")
                    .map_err(|err| err.reanchor_line_column(line_no, column_no))?,
            ),
            line_no,
        )),
        "program_model" => output.push(CanonicalAssignment::new(
            CanonicalAssignmentValue::ProgramModel(
                parse_pipeline_single_arg(args, "program_model")
                    .map_err(|err| err.reanchor_line_column(line_no, column_no))?,
            ),
            line_no,
        )),
        "operation" => {
            let value = parse_pipeline_single_arg(args, "operation")
                .map_err(|err| err.reanchor_line_column(line_no, column_no))?;
            output.push(CanonicalAssignment::new(
                CanonicalAssignmentValue::Operation(context.host.parse_operation(&value)),
                line_no,
            ));
        }
        "timing" => {
            if expansion.timing_line.replace(line_no).is_some() {
                return Err(
                    SyntaxError::InvalidValue("only one timing policy per program".into())
                        .at_line_column(line_no, Some(column_no)),
                );
            }
            let fields = parse_pipeline_keywords_with_columns(args, &call.arg_columns, "timing")
                .map_err(|err| err.at_line(line_no))?;
            let Some(timeout) = fields.get("timeout_ms").filter(|_| fields.len() == 1) else {
                return Err(
                    SyntaxError::InvalidValue("timing requires only timeout_ms".into())
                        .at_line_column(line_no, Some(column_no)),
                );
            };
            let value =
                parse_pipeline_u64(timeout, "timeout_ms").map_err(|e| e.at_line(line_no))?;
            if value == 0 || value > i64::MAX as u64 {
                return Err(SyntaxError::InvalidValue(
                    "timeout_ms must be a positive signed 64-bit duration".into(),
                )
                .at_line_column(line_no, Some(timeout.value_column)));
            }
            output.push(CanonicalAssignment::new(
                CanonicalAssignmentValue::Timing(value),
                line_no,
            ));
        }
        "key" | "reply" | "follow" | "assert" => {
            let invalid = |message: &str| {
                SyntaxError::InvalidValue(message.into()).at_line_column(line_no, Some(column_no))
            };
            let Some(CanonicalAssignmentValue::Completion(
                gewylang_syntax::Completion::Transaction(plan),
            )) = expansion
                .completion_index
                .and_then(|i| output.get_mut(i))
                .map(|a| &mut a.value)
            else {
                return Err(invalid(
                    "key, reply, follow and assert require a preceding transaction",
                ));
            };
            if call.name == "assert" {
                if plan.follow().is_none() {
                    return Err(invalid("assert requires a preceding follow"));
                }
                let Some((kind, values)) = args.split_first() else {
                    return Err(invalid("expected assert terminal, path or latency"));
                };
                let kind = parse_pipeline_literal_cow(kind)
                    .map_err(|err| err.reanchor_line_column(line_no, column_no))?;
                return match kind.as_ref() {
                    "terminal" | "path" => {
                        let replies = values
                            .iter()
                            .map(|arg| parse_pipeline_literal_cow(arg))
                            .collect::<Result<Vec<_>, _>>()
                            .map_err(|err| err.reanchor_line_column(line_no, column_no))?;
                        if kind == "path" {
                            plan.assert_path(&replies)
                        } else {
                            plan.assert_terminals(&replies)
                        }
                    }
                    "latency" => {
                        let fields = parse_pipeline_keywords_with_columns(
                            values,
                            call.arg_columns.get(1..).unwrap_or_default(),
                            "assert",
                        )
                        .map_err(|e| e.at_line(line_no))?;
                        let numeric = |name: &str| {
                            fields
                                .get(name)
                                .map(|field| parse_pipeline_u64(field, name))
                                .transpose()
                                .map_err(|e| e.at_line(line_no))
                        };
                        let limits = [
                            numeric("total_ms")?,
                            numeric("wait_ms")?,
                            numeric("gap_ms")?,
                        ];
                        if fields.len() != limits.iter().flatten().count() {
                            return Err(invalid(
                                "assert latency accepts only total_ms, wait_ms and gap_ms",
                            ));
                        }
                        plan.assert_latency(limits[0], limits[1], limits[2])
                    }
                    _ => Err("expected assert terminal, path or latency"),
                }
                .map_err(invalid);
            }
            let arity = match call.name.as_str() {
                "reply" => 3,
                "follow" => 4,
                _ => args.len(),
            };
            let (args, timeout, rounds) = if args.len() > arity {
                let fields = parse_pipeline_keywords_with_columns(
                    &args[arity..],
                    call.arg_columns.get(arity..).unwrap_or_default(),
                    &call.name,
                )
                .map_err(|e| e.at_line(line_no))?;
                let numeric = |name: &str| {
                    fields
                        .get(name)
                        .map(|field| parse_pipeline_u64(field, name))
                        .transpose()
                        .map_err(|e| e.at_line(line_no))
                };
                let timeout = numeric("timeout_ms")?;
                let rounds = if call.name == "follow" {
                    numeric("max_rounds")?
                } else {
                    None
                };
                if fields.len() != usize::from(timeout.is_some()) + usize::from(rounds.is_some()) {
                    return Err(invalid(
                        "reply accepts timeout_ms; follow accepts timeout_ms and max_rounds",
                    ));
                }
                (&args[..arity], timeout, rounds)
            } else {
                (args, None, None)
            };
            let names = args
                .iter()
                .map(|arg| parse_pipeline_literal_cow(arg))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|err| err.reanchor_line_column(line_no, column_no))?;
            match (call.name.as_str(), names.as_slice()) {
                ("key", fields) => plan.set_key(fields),
                ("follow", [source, result, next, field]) => {
                    plan.set_follow_with_limits(source, result, next, field, timeout, rounds)
                }
                ("follow", _) => Err("expected follow request, reply, next_request, marker_field"),
                ("reply", [request, reply, action]) => {
                    plan.add_reply_with_timeout(request, reply, action, timeout)
                }
                _ => Err("expected reply request, response, action"),
            }
            .map_err(invalid)?;
        }
        "when" | "optional" | "repeat" | "bind" | "compare" | "partition" => {
            let invalid = |message: &str| {
                SyntaxError::InvalidValue(message.into()).at_line_column(line_no, Some(column_no))
            };
            let Some((_, _, builder)) = &mut expansion.branch else {
                return Err(invalid(
                    "when, optional, repeat, bind, compare and partition require a preceding branch",
                ));
            };
            let (args, bounds) = if call.name == "repeat" {
                let n = args
                    .iter()
                    .position(|arg| looks_like_pipeline_keyword_arg(arg))
                    .unwrap_or(args.len());
                let columns = call.arg_columns.get(n..).unwrap_or_default();
                let fields = parse_pipeline_keywords_with_columns(&args[n..], columns, "repeat")
                    .map_err(|e| e.at_line(line_no))?;
                let (Some(min), Some(max), 2) =
                    (fields.get("min"), fields.get("max"), fields.len())
                else {
                    return Err(invalid(
                        "repeat requires ordered phases followed by min: and max:",
                    ));
                };
                let min = parse_pipeline_u64(min, "min").map_err(|e| e.at_line(line_no))?;
                let max = parse_pipeline_u64(max, "max").map_err(|e| e.at_line(line_no))?;
                (&args[..n], Some((min, max)))
            } else {
                (args, None)
            };
            let values = args
                .iter()
                .map(|arg| parse_pipeline_literal_cow(arg))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|err| err.reanchor_line_column(line_no, column_no))?;
            match (call.name.as_str(), values.as_slice(), bounds) {
                ("repeat", phases, Some((min, max))) => builder.repeat(phases, min, max),
                ("partition", fields, _) => builder.partition(fields),
                ("bind", [phase, field, name], _) => builder.bind(phase, field, name),
                ("compare", [phase, field, op, name], _) => builder.compare(phase, field, op, name),
                ("bind", ..) => Err("expected bind phase, field, variable"),
                ("compare", ..) => Err("expected compare phase, field, operator, variable"),
                ("optional", [phase], _) => builder.optional(phase),
                ("when", [terminal, phases @ ..], _) => builder.when(terminal, phases),
                _ => Err("expected optional phase or when terminal, phase, ..."),
            }
            .map_err(invalid)?;
        }
        "branch" | "sequence" | "transaction" => {
            if expansion.completion_index.is_some() {
                return Err(SyntaxError::InvalidValue(
                    "only one sequence, transaction or branch per program".into(),
                )
                .at_line_column(line_no, Some(column_no)));
            }
            let (positional, overflow) = if call.name == "transaction" && args.len() > 1 {
                let columns = call.arg_columns.get(1..).unwrap_or_default();
                if !looks_like_pipeline_keyword_arg(&args[1]) {
                    return Err(SyntaxError::InvalidValue(
                        "transaction expects one retry policy followed by optional overflow:"
                            .into(),
                    )
                    .at_line_column(line_no, columns.first().copied()));
                }
                let mut fields =
                    parse_pipeline_keywords_with_columns(&args[1..], columns, "transaction")
                        .map_err(|err| err.at_line(line_no))?;
                let Some(field) = fields.remove("overflow").filter(|_| fields.is_empty()) else {
                    return Err(SyntaxError::InvalidValue(
                        "transaction accepts only the overflow: keyword".into(),
                    )
                    .at_line_column(line_no, columns.first().copied()));
                };
                (&args[..1], Some(field))
            } else {
                (args, None)
            };
            let mut values = positional
                .iter()
                .map(|arg| parse_pipeline_literal_cow(arg))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|err| err.reanchor_line_column(line_no, column_no))?;
            if let Some(field) = overflow {
                values.push(field.value);
            }
            if call.name == "branch" {
                let [scope] = values.as_slice() else {
                    return Err(SyntaxError::InvalidValue(
                        "branch requires exactly one scope".into(),
                    )
                    .at_line(line_no));
                };
                let builder = gewylang_syntax::BranchBuilder::new(scope).map_err(|message| {
                    SyntaxError::InvalidValue(message.into()).at_line(line_no)
                })?;
                expansion.branch = Some((output.len(), line_no, builder));
                expansion.completion_index = Some(output.len());
                return Ok(());
            }
            let policy = gewylang_syntax::Completion::parse(&call.name, &values).map_err(
                |(index, message)| {
                    SyntaxError::InvalidValue(message.into()).at_line_column(
                        line_no,
                        Some(call.arg_columns.get(index).copied().unwrap_or(column_no)),
                    )
                },
            )?;
            expansion.completion_index = Some(output.len());
            output.push(CanonicalAssignment::new(
                CanonicalAssignmentValue::Completion(policy),
                line_no,
            ));
        }
        "param" => output.push(CanonicalAssignment::new(
            lower_pipeline_param(context.host, args)
                .map_err(|err| err.reanchor_line_column(line_no, column_no))?,
            line_no,
        )),
        "evidence" => output.push(CanonicalAssignment::new(
            lower_pipeline_evidence(context.host, args)
                .map_err(|err| err.reanchor_line_column(line_no, column_no))?,
            line_no,
        )),
        "program_rule" | "reason_rule" | "observe" => {
            if call.name == "observe" {
                // Charge both canonical rules against the existing expansion budget.
                expansion.consume(line_no)?;
            }
            lower_pipeline_rules(context.host, call, args, output)
                .map_err(|err| err.at_line(line_no))?;
        }
        other => {
            return Err(SyntaxError::InvalidValue(format!(
                "unknown pipeline DSL step '{other}'. {}",
                pipeline_available_steps_message()
            ))
            .at_line(line_no));
        }
    }
    Ok(())
}

fn build_pipeline_function_bindings<H: SemanticHost>(
    host: &H,
    function: &PipelineFunction,
    use_call: &PipelineUseCall,
) -> Result<BTreeMap<String, String>, SyntaxError> {
    let function_name = &use_call.function_name;
    let signature = format_pipeline_function_signature(function_name, &function.params);
    let required_count = function
        .params
        .iter()
        .filter(|param| param.default_value.is_none())
        .count();
    if let Some(unknown_name) = use_call.named_args.keys().find(|name| {
        !function
            .params
            .iter()
            .any(|param| param.name == name.as_str())
    }) {
        return Err(SyntaxError::InvalidValue(format!(
            "pipeline function call does not match {signature}: unknown named parameter '{unknown_name}'. {}",
            known_pipeline_params_message(function_name, function)
        ))
        .at_line_column(0, Some(1)));
    }
    if use_call.positional_args.len() > function.params.len() {
        return Err(SyntaxError::InvalidValue(format!(
            "pipeline function call does not match {signature}: expected at most {} positional args, got {}",
            function.params.len(),
            use_call.positional_args.len()
        ))
        .at_line_column(0, Some(1)));
    }
    if use_call.positional_args.len() + use_call.named_args.len() < required_count
        || use_call.positional_args.len() + use_call.named_args.len() > function.params.len()
    {
        let arity = if required_count == function.params.len() {
            format!("{}", function.params.len())
        } else {
            format!("{} to {}", required_count, function.params.len())
        };
        return Err(SyntaxError::InvalidValue(format!(
            "pipeline function call does not match {signature}: expected {arity} args, got {}",
            use_call.positional_args.len() + use_call.named_args.len()
        ))
        .at_line_column(0, Some(1)));
    }

    let mut bindings = BTreeMap::new();
    for param in function.params.iter().take(use_call.positional_args.len()) {
        if use_call.named_args.contains_key(&param.name) {
            return Err(SyntaxError::InvalidValue(format!(
                "pipeline function call does not match {signature}: parameter '{}' received both positional and named values",
                param.name
            ))
            .at_line_column(0, Some(1)));
        }
    }
    for (index, param) in function.params.iter().enumerate() {
        if let Some(actual) = use_call.positional_args.get(index) {
            if let Some(kind) = param.inferred_kind {
                host.validate_pipeline_param_value_kind(
                    &actual.raw,
                    kind,
                    &format!(
                        "pipeline function '{function_name}' parameter '{}'",
                        param.name
                    ),
                )?;
            }
            bindings.insert(param.name.clone(), actual.value.clone());
            continue;
        }
        if let Some(actual) = use_call.named_args.get(&param.name) {
            if let Some(kind) = param.inferred_kind {
                host.validate_pipeline_param_value_kind(
                    &actual.raw,
                    kind,
                    &format!(
                        "pipeline function '{function_name}' parameter '{}'",
                        param.name
                    ),
                )?;
            }
            bindings.insert(param.name.clone(), actual.value.clone());
            continue;
        }
        let default_value = param.default_value.as_ref().ok_or_else(|| {
            SyntaxError::InvalidValue(format!(
                "pipeline function call does not match {signature}: missing required parameter '{}'",
                param.name
            ))
            .at_line_column(0, Some(1))
        })?;
        let default_context = format!(
            "default value for parameter '{}' in {signature}",
            param.name
        );
        let resolved = substitute_pipeline_arg(default_value, &bindings, &default_context)?;
        if let Some(kind) = param.inferred_kind {
            host.validate_pipeline_param_value_kind(
                &resolved,
                kind,
                &format!(
                    "default value for pipeline function '{function_name}' parameter '{}'",
                    param.name
                ),
            )?;
        }
        bindings.insert(param.name.clone(), parse_pipeline_literal(&resolved)?);
    }
    Ok(bindings)
}

pub fn substitute_pipeline_arg(
    arg: &str,
    bindings: &BTreeMap<String, String>,
    context: &str,
) -> Result<String, SyntaxError> {
    ensure_expanded_value_size(arg.len(), context)?;
    if !arg.contains('$') {
        return Ok(arg.to_string());
    }
    let (mut current, changed) = substitute_pipeline_arg_once(arg, bindings, context)?;
    if !changed || !current.contains('$') {
        return Ok(current);
    }
    let mut iterations = 1usize;
    loop {
        let (next, changed) = substitute_pipeline_arg_once(&current, bindings, context)?;
        current = next;
        if !changed || !current.contains('$') {
            return Ok(current);
        }
        iterations += 1;
        if iterations > 32 {
            return Err(SyntaxError::InvalidValue(format!(
                "pipeline placeholder expansion exceeded 32 substitutions while {context}"
            ))
            .at_line_column(0, Some(1)));
        }
    }
}

fn substitute_pipeline_arg_once(
    arg: &str,
    bindings: &BTreeMap<String, String>,
    context: &str,
) -> Result<(String, bool), SyntaxError> {
    let bytes = arg.as_bytes();
    let mut output = String::with_capacity(arg.len().min(MAX_GEWYLANG_EXPANDED_VALUE_BYTES));
    let mut index = 0usize;
    let mut copy_start = 0usize;
    let mut changed = false;
    let mut in_string = false;
    let mut escaped = false;

    while index < bytes.len() {
        let byte = bytes[index];
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
            index += 1;
            continue;
        }
        if byte == b'"' {
            in_string = true;
            index += 1;
            continue;
        }
        if byte != b'$' {
            index += 1;
            continue;
        }

        let next = index + 1;
        let Some(&next_byte) = bytes.get(next) else {
            index += 1;
            continue;
        };

        if next_byte == b'{' {
            let start_column = index + 1;
            let name_start = next + 1;
            let Some(close_offset) = bytes[name_start..].iter().position(|byte| *byte == b'}')
            else {
                return Err(SyntaxError::InvalidValue(format!(
                    "unclosed pipeline placeholder in '{arg}'"
                ))
                .at_line_column(0, Some(start_column)));
            };
            let name_end = name_start + close_offset;
            let key = arg[name_start..name_end].trim();
            let value = bindings.get(key).ok_or_else(|| {
                let names = bindings.keys().cloned().collect::<Vec<_>>();
                SyntaxError::InvalidValue(pipeline_unknown_placeholder_message(
                    context, key, &names,
                ))
                .at_line_column(0, Some(start_column + 2))
            })?;
            push_bounded_expanded_value(&mut output, &arg[copy_start..index], context)?;
            push_bounded_expanded_value(&mut output, value, context)?;
            changed = true;
            index = name_end + 1;
            copy_start = index;
            continue;
        }

        if is_pipeline_placeholder_byte(next_byte) {
            let mut end = next + 1;
            while end < bytes.len() && is_pipeline_placeholder_byte(bytes[end]) {
                end += 1;
            }
            let key = &arg[next..end];
            let value = bindings.get(key).ok_or_else(|| {
                let names = bindings.keys().cloned().collect::<Vec<_>>();
                SyntaxError::InvalidValue(pipeline_unknown_placeholder_message(
                    context, key, &names,
                ))
                .at_line_column(0, Some(index + 2))
            })?;
            push_bounded_expanded_value(&mut output, &arg[copy_start..index], context)?;
            push_bounded_expanded_value(&mut output, value, context)?;
            changed = true;
            index = end;
            copy_start = index;
            continue;
        }

        index += 1;
    }

    push_bounded_expanded_value(&mut output, &arg[copy_start..], context)?;
    Ok((output, changed))
}

fn push_bounded_expanded_value(
    output: &mut String,
    value: &str,
    context: &str,
) -> Result<(), SyntaxError> {
    let expanded_len = output
        .len()
        .checked_add(value.len())
        .ok_or_else(|| expanded_value_too_large(context))?;
    ensure_expanded_value_size(expanded_len, context)?;
    output.push_str(value);
    Ok(())
}

fn ensure_expanded_value_size(len: usize, context: &str) -> Result<(), SyntaxError> {
    if len > MAX_GEWYLANG_EXPANDED_VALUE_BYTES {
        return Err(expanded_value_too_large(context));
    }
    Ok(())
}

fn expanded_value_too_large(context: &str) -> SyntaxError {
    SyntaxError::InvalidValue(format!(
        "pipeline expanded value exceeds {MAX_GEWYLANG_EXPANDED_VALUE_BYTES} bytes while {context}"
    ))
    .at_line_column(0, Some(1))
}

fn is_pipeline_placeholder_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-')
}

fn known_pipeline_params_message(function_name: &str, function: &PipelineFunction) -> String {
    if function.params.is_empty() {
        return pipeline_declared_params_message(
            &format_pipeline_function_signature(function_name, &function.params),
            &[],
        );
    }
    let signature = format_pipeline_function_signature(function_name, &function.params);
    let known = function
        .params
        .iter()
        .map(|param| param.name.clone())
        .collect::<Vec<_>>();
    pipeline_declared_params_message(&signature, &known)
}

fn parse_pipeline_keywords_with_columns<'a>(
    args: &'a [String],
    arg_columns: &[usize],
    step: &str,
) -> Result<BTreeMap<&'a str, PipelineKeywordArg<'a>>, SyntaxError> {
    let mut keywords = BTreeMap::new();
    for (arg, arg_column) in args.iter().zip(arg_columns.iter()) {
        let (key, value) = arg.split_once(':').ok_or_else(|| {
            SyntaxError::InvalidValue(format!(
                "pipeline step '{step}' expected keyword argument, got '{arg}'"
            ))
            .at_line_column(0, Some(*arg_column))
        })?;
        let key = key.trim();
        if !is_pipeline_identifier(key) {
            return Err(SyntaxError::InvalidValue(format!(
                "pipeline step '{step}' received invalid keyword field name '{key}'"
            ))
            .at_line_column(0, Some(*arg_column)));
        }
        if keywords.contains_key(key) {
            let message = if matches!(step, "program_rule" | "reason_rule" | "observe") {
                format!("pipeline rule received duplicate field '{key}'")
            } else {
                format!("pipeline step '{step}' received duplicate field '{key}'")
            };
            return Err(SyntaxError::InvalidValue(message).at_line_column(0, Some(*arg_column)));
        }
        let value_trimmed = value.trim();
        let value_offset = value.find(value_trimmed).unwrap_or(0);
        keywords.insert(
            key,
            PipelineKeywordArg {
                value: parse_pipeline_literal_cow(value)?,
                value_column: arg_column + key.len() + 1 + value_offset,
            },
        );
    }
    Ok(keywords)
}

fn canonicalize_pipeline_rule_keywords<'a>(
    keywords: BTreeMap<&str, PipelineKeywordArg<'a>>,
    step: &str,
    call_column: usize,
) -> Result<BTreeMap<&'static str, PipelineKeywordArg<'a>>, SyntaxError> {
    let mut canonical = BTreeMap::new();
    for (key, value) in keywords {
        let Some((normalized, _)) = pipeline_rule_field(step, key) else {
            return Err(SyntaxError::InvalidValue(format!(
                "pipeline rule received unknown field '{key}'"
            ))
            .at_line_column(0, Some(value.value_column)));
        };
        if canonical.insert(normalized, value).is_some() {
            return Err(SyntaxError::InvalidValue(format!(
                "pipeline rule received duplicate field '{normalized}'"
            ))
            .at_line_column(0, Some(call_column)));
        }
    }
    Ok(canonical)
}

fn normalize_pipeline_rule_args<'a>(
    args: &'a [String],
    arg_columns: &[usize],
    step: &str,
    call_column: usize,
) -> Result<BTreeMap<&'static str, PipelineKeywordArg<'a>>, SyntaxError> {
    let fields = pipeline_rule_positionals(step);
    if fields.is_empty() {
        let named = parse_pipeline_keywords_with_columns(args, arg_columns, step)?;
        return canonicalize_pipeline_rule_keywords(named, step, call_column);
    }
    let positional_limit = fields.len();
    let has_keywords = args.iter().any(|arg| looks_like_pipeline_keyword_arg(arg));
    if !has_keywords {
        if args.len() != positional_limit {
            return Err(SyntaxError::InvalidValue(format!(
                "pipeline step '{step}' positional shorthand expects exactly 4 arguments"
            ))
            .at_line_column(0, Some(call_column)));
        }
        let mut keywords = BTreeMap::new();
        for ((field, arg), arg_column) in fields.iter().zip(args.iter()).zip(arg_columns.iter()) {
            keywords.insert(
                *field,
                PipelineKeywordArg {
                    value: parse_pipeline_literal_cow(arg)?,
                    value_column: *arg_column,
                },
            );
        }
        return Ok(keywords);
    }

    let positional_count = args
        .iter()
        .take_while(|arg| !looks_like_pipeline_keyword_arg(arg))
        .count();
    if positional_count > positional_limit {
        return Err(SyntaxError::InvalidValue(format!(
            "pipeline step '{step}' positional shorthand accepts at most 4 leading arguments"
        ))
        .at_line_column(0, Some(call_column)));
    }
    if args
        .iter()
        .skip(positional_count)
        .any(|arg| !looks_like_pipeline_keyword_arg(arg))
    {
        return Err(SyntaxError::InvalidValue(format!(
            "pipeline step '{step}' cannot place positional arguments after named arguments"
        ))
        .at_line_column(0, Some(call_column)));
    }

    let mut keywords = BTreeMap::new();
    for ((field, arg), arg_column) in fields
        .iter()
        .zip(args.iter().take(positional_count))
        .zip(arg_columns.iter().take(positional_count))
    {
        keywords.insert(
            *field,
            PipelineKeywordArg {
                value: parse_pipeline_literal_cow(arg)?,
                value_column: *arg_column,
            },
        );
    }
    let remaining_keywords = parse_pipeline_keywords_with_columns(
        &args[positional_count..],
        &arg_columns[positional_count..],
        step,
    )?;
    for (key, value) in remaining_keywords {
        if keywords.insert(key, value).is_some() {
            return Err(SyntaxError::InvalidValue(format!(
                "pipeline step '{step}' received duplicate rule field"
            ))
            .at_line_column(0, Some(call_column)));
        }
    }
    canonicalize_pipeline_rule_keywords(keywords, step, call_column)
}

fn lower_pipeline_window<H: SemanticHost>(
    host: &H,
    args: &[String],
    arg_columns: &[usize],
    call_column: usize,
    line_no: usize,
    output: &mut Vec<CanonicalAssignment<H>>,
) -> Result<(), SyntaxError> {
    if args.len() == 1 && !looks_like_pipeline_keyword_arg(&args[0]) {
        let id = parse_pipeline_literal_cow(&args[0])?;
        let value_column = arg_columns.first().copied().unwrap_or(call_column);
        output.push(CanonicalAssignment::new(
            CanonicalAssignmentValue::Window(
                host.parse_window_profile(&id)
                    .map_err(|err| err.at_line_column(0, Some(value_column)))?,
            ),
            line_no,
        ));
        return Ok(());
    }
    let keywords = parse_pipeline_keywords_with_columns(args, arg_columns, "window")?;
    if let Some((field, value)) = keywords
        .iter()
        .find(|(field, _)| !matches!(**field, "duration_ms" | "lateness_ms"))
    {
        return Err(SyntaxError::InvalidValue(format!(
            "pipeline step 'window' received unknown field '{field}'"
        ))
        .at_line_column(0, Some(value.value_column)));
    }
    let duration_ms = keywords
        .get("duration_ms")
        .ok_or(SyntaxError::MissingField("duration_ms").at_line_column(0, Some(call_column)))?;
    let lateness_ms = keywords
        .get("lateness_ms")
        .ok_or(SyntaxError::MissingField("lateness_ms").at_line_column(0, Some(call_column)))?;
    output.push(CanonicalAssignment::new(
        CanonicalAssignmentValue::WindowDuration(parse_pipeline_u64(duration_ms, "duration_ms")?),
        line_no,
    ));
    output.push(CanonicalAssignment::new(
        CanonicalAssignmentValue::WindowLateness(parse_pipeline_u64(lateness_ms, "lateness_ms")?),
        line_no,
    ));
    Ok(())
}

fn parse_pipeline_u64(arg: &PipelineKeywordArg<'_>, field: &str) -> Result<u64, SyntaxError> {
    arg.value.parse::<u64>().map_err(|_| {
        SyntaxError::InvalidValue(format!("invalid u64 for '{field}': '{}'", arg.value))
            .at_line_column(0, Some(arg.value_column))
    })
}

fn lower_pipeline_param<H: SemanticHost>(
    host: &H,
    args: &[String],
) -> Result<CanonicalAssignmentValue<H>, SyntaxError> {
    if args.len() != 2 {
        return Err(SyntaxError::InvalidValue(
            "pipeline step 'param' expects target and value".into(),
        )
        .at_line_column(0, Some(1)));
    }
    let target = parse_pipeline_literal_cow(&args[0])?;
    let (fragment_id, key) = target
        .split_once('.')
        .ok_or_else(|| SyntaxError::InvalidValue(format!("invalid param target '{target}'")))?;
    let value = parse_pipeline_literal_cow(&args[1])?;
    let value = host.parse_fragment_param_value(value.as_ref())?;
    Ok(CanonicalAssignmentValue::FragmentParam {
        fragment_id: fragment_id.trim().to_string(),
        key: key.trim().to_string(),
        value,
    })
}

fn lower_pipeline_evidence<H: SemanticHost>(
    host: &H,
    args: &[String],
) -> Result<CanonicalAssignmentValue<H>, SyntaxError> {
    if args.len() != 2 {
        return Err(SyntaxError::InvalidValue(
            "pipeline step 'evidence' expects fact kind and tier".into(),
        )
        .at_line_column(0, Some(1)));
    }
    let fact_kind_id = parse_pipeline_literal_cow(&args[0])?;
    let fact_kind = host.parse_fact_kind(fact_kind_id.as_ref())?;
    let tier_id = parse_pipeline_literal_cow(&args[1])?;
    let tier = host.parse_evidence_tier(tier_id.as_ref())?;
    Ok(CanonicalAssignmentValue::EvidenceOverride { fact_kind, tier })
}

// The host still owns the two signal vocabularies. Share the field validation
// and source locations, and do not emit half an observation on a host error.
fn lower_pipeline_rules<H: SemanticHost>(
    host: &H,
    call: &PipelineCall,
    args: &[String],
    output: &mut Vec<CanonicalAssignment<H>>,
) -> Result<(), SyntaxError> {
    let step = call.name.as_str();
    let column = call.column_no;
    let fields = normalize_pipeline_rule_args(args, &call.arg_columns, step, column)?;
    let required = |name: &'static str| {
        fields
            .get(name)
            .map(|arg| LocatedSemanticValue {
                value: arg.value.as_ref(),
                column: arg.value_column,
            })
            .ok_or_else(|| SyntaxError::MissingField(name).at_line_column(0, Some(column)))
    };
    let predicate = required("predicate")?;
    let stage = (step != "reason_rule")
        .then(|| required("stage"))
        .transpose()?;
    let event = (step != "program_rule")
        .then(|| required("key_event"))
        .transpose()?;
    let narrative = required("narrative")?.value;
    let dedupe = required("dedupe")?;
    let scope = lower_rule_scope(&fields)?;
    let dedupe =
        parse_bool(dedupe.value).map_err(|err| err.reanchor_line_column(0, dedupe.column))?;
    let program_rule = |stage, scope| {
        host.build_program_rule(ProgramRuleInput {
            predicate,
            stage,
            narrative,
            dedupe,
            scope,
        })
    };
    let reason_rule = |key_event, scope| {
        host.build_reason_rule(ReasonRuleInput {
            predicate,
            key_event,
            narrative,
            dedupe,
            scope,
        })
    };
    let (program, reason) = match (stage, event) {
        (Some(stage), Some(event)) => (
            Some(program_rule(stage, scope.clone())?),
            Some(reason_rule(event, scope)?),
        ),
        (Some(stage), None) => (Some(program_rule(stage, scope)?), None),
        (None, Some(event)) => (None, Some(reason_rule(event, scope)?)),
        (None, None) => {
            return Err(SyntaxError::MissingField("stage").at_line_column(0, Some(column)));
        }
    };
    if let Some(rule) = program {
        output.push(CanonicalAssignment::new(
            CanonicalAssignmentValue::ProgramRule(rule),
            call.line_no,
        ));
    }
    if let Some(rule) = reason {
        output.push(CanonicalAssignment::new(
            CanonicalAssignmentValue::ReasonRule(rule),
            call.line_no,
        ));
    }
    Ok(())
}

fn lower_rule_scope(
    keywords: &BTreeMap<&'static str, PipelineKeywordArg<'_>>,
) -> Result<RuleScope, SyntaxError> {
    let module = keywords
        .get("module")
        .map(|value| value.value.as_ref().to_string());
    let phase = keywords
        .get("phase")
        .map(|value| value.value.as_ref().to_string());
    if module.is_none()
        && let Some(phase) = keywords.get("phase")
    {
        return Err(SyntaxError::InvalidValue(format!(
            "pipeline rule phase '{}' requires module",
            phase.value
        ))
        .at_line_column(0, Some(phase.value_column)));
    }
    Ok(RuleScope { module, phase })
}

fn parse_bool(value: &str) -> Result<bool, SyntaxError> {
    match value {
        "true" => Ok(true),
        "false" => Ok(false),
        other => Err(SyntaxError::InvalidValue(format!("invalid bool '{other}'"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholder_expansion_limit_rejects_partially_resolved_output() {
        let mut bindings = BTreeMap::new();
        for index in 0..34 {
            bindings.insert(format!("p{index}"), format!("$p{}", index + 1));
        }
        bindings.insert("p34".to_string(), "done".to_string());

        let err = substitute_pipeline_arg("$p0", &bindings, "test expansion")
            .expect_err("deep placeholder chains must fail closed");
        assert!(matches!(
            err.root(),
            SyntaxError::InvalidValue(message)
                if message == "pipeline placeholder expansion exceeded 32 substitutions while test expansion"
        ));
    }

    #[test]
    fn placeholder_substitution_treats_strings_as_opaque() {
        let bindings = BTreeMap::from([("name".to_string(), "resolved".to_string())]);
        assert_eq!(
            substitute_pipeline_arg(r#""literal $name costs $5""#, &bindings, "test").unwrap(),
            r#""literal $name costs $5""#
        );
        assert_eq!(
            substitute_pipeline_arg("$name", &bindings, "test").unwrap(),
            "resolved"
        );
        assert_eq!(
            substitute_pipeline_arg("前-${name}-${ name }-后", &bindings, "test").unwrap(),
            "前-resolved-resolved-后"
        );
    }

    #[test]
    fn placeholder_substitution_rejects_exponential_output_growth() {
        let bindings = BTreeMap::from([(
            "value".to_string(),
            "x".repeat(MAX_GEWYLANG_EXPANDED_VALUE_BYTES / 2 + 1),
        )]);

        let err = substitute_pipeline_arg("$value$value", &bindings, "test expansion")
            .expect_err("expanded values must remain bounded");
        assert!(matches!(
            err.root(),
            SyntaxError::InvalidValue(message)
                if message.contains("pipeline expanded value exceeds")
        ));
    }

    #[test]
    fn rule_aliases_share_the_same_duplicate_slot() {
        let args = vec![
            "pred: :process_bound".to_string(),
            "predicate: :process_bound".to_string(),
            "stage: :process_bound".to_string(),
            "narrative: :process_bound".to_string(),
            "dedupe: true".to_string(),
        ];
        let err = normalize_pipeline_rule_args(&args, &[1; 5], "program_rule", 1)
            .expect_err("canonical aliases must still be rejected as duplicates");
        assert!(matches!(
            err.root(),
            SyntaxError::InvalidValue(message)
                if message == "pipeline rule received duplicate field 'predicate'"
        ));
    }
}
