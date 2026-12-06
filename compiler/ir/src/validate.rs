//! The invariants of PIR (ADR-0038), which lowering upholds and code
//! generation relies on. A program that breaks one reveals a bug in
//! lowering.

use std::fmt;

use crate::{
    BinaryOp, BlockId, CheckedOp, Const, Function, Inst, Operand, Program, Terminator, Ty, UnaryOp,
    Value,
};

/// A broken invariant: where it is and what it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invalid {
    /// The function, or the program if empty.
    pub function: Box<str>,
    /// The block, if the problem is in one.
    pub block: Option<u32>,
    /// The problem.
    pub problem: String,
}

impl fmt::Display for Invalid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid PIR")?;
        if !self.function.is_empty() {
            write!(f, " in `{}`", self.function)?;
        }
        if let Some(block) = self.block {
            write!(f, ", bb{block}")?;
        }
        write!(f, ": {}", self.problem)
    }
}

/// Checks the structural and type invariants of `program`: the entry
/// signature, the existence and types of referenced locals, functions and
/// blocks, operand compatibility, constant integer ranges, returns and
/// function names without NUL bytes.
///
/// This is not a verifier for untrusted executable IR. Lowering must also
/// ensure that every local is initialized before it is read, operations
/// with restricted inputs are reached only after their checks, and
/// `Unreachable` terminators cannot execute. This function does not prove
/// those path-sensitive properties.
///
/// # Errors
///
/// Returns the first broken invariant found.
pub fn validate(program: &Program) -> Result<(), Invalid> {
    let fail = |problem: String| Invalid {
        function: "".into(),
        block: None,
        problem,
    };
    let main = program
        .function(program.main)
        .ok_or_else(|| fail(format!("no function f{} for `main`", program.main.0)))?;
    if main.params != 0 || main.ret != Ty::Unit {
        return Err(fail("`main` takes parameters or returns a value".into()));
    }
    for function in &program.functions {
        Checker { program, function }.function()?;
    }
    Ok(())
}

struct Checker<'a> {
    program: &'a Program,
    function: &'a Function,
}

impl Checker<'_> {
    fn fail(&self, block: Option<usize>, problem: String) -> Invalid {
        Invalid {
            function: self.function.name.clone(),
            block: block.and_then(|block| u32::try_from(block).ok()),
            problem,
        }
    }

    fn function(&self) -> Result<(), Invalid> {
        let function = self.function;
        if function.name.contains('\0') {
            return Err(self.fail(None, "a function name contains NUL".into()));
        }
        if function.params as usize > function.locals.len() {
            return Err(self.fail(None, "more parameters than locals".into()));
        }
        if let Some(local) = function.locals.iter().position(|&ty| ty == Ty::Unit) {
            return Err(self.fail(None, format!("_{local} has the type `()`")));
        }
        if function.blocks.is_empty() {
            return Err(self.fail(None, "no blocks".into()));
        }
        for (index, block) in function.blocks.iter().enumerate() {
            let here = Some(index);
            for inst in &block.insts {
                self.inst(inst)
                    .map_err(|problem| self.fail(here, problem))?;
            }
            self.terminator(&block.terminator)
                .map_err(|problem| self.fail(here, problem))?;
        }
        Ok(())
    }

    fn inst(&self, inst: &Inst) -> Result<(), String> {
        match inst {
            Inst::Assign(local, value) => {
                let target = self.local(Operand::Local(*local))?;
                let ty = self.value(value)?;
                if ty != target {
                    return Err(format!("assigns a `{ty}` to _{}, a `{target}`", local.0));
                }
            }
            Inst::Call { dest, func, args } => {
                let callee = self
                    .program
                    .function(*func)
                    .ok_or_else(|| format!("calls f{}, which does not exist", func.0))?;
                let params = callee.param_tys();
                if args.len() != params.len() {
                    return Err(format!(
                        "calls `{}` with {} arguments",
                        callee.name,
                        args.len()
                    ));
                }
                for (arg, &param) in args.iter().zip(params) {
                    let ty = self.operand(arg)?;
                    if ty != param {
                        return Err(format!(
                            "passes a `{ty}` for a `{param}` to `{}`",
                            callee.name
                        ));
                    }
                }
                if let Some(dest) = dest {
                    let ty = self.local(Operand::Local(*dest))?;
                    if ty != callee.ret {
                        return Err(format!(
                            "assigns the `{}` of `{}` to a `{ty}`",
                            callee.ret, callee.name
                        ));
                    }
                }
            }
            Inst::Print(operand) => {
                if self.operand(operand)? == Ty::Unit {
                    return Err("prints `()`".into());
                }
            }
            Inst::PrintNewline => {}
        }
        Ok(())
    }

    fn terminator(&self, terminator: &Terminator) -> Result<(), String> {
        match terminator {
            Terminator::Goto(target) => self.block(*target),
            Terminator::Branch {
                cond,
                then,
                otherwise,
            } => {
                let ty = self.operand(cond)?;
                if ty != Ty::Bool {
                    return Err(format!("branches on a `{ty}`"));
                }
                self.block(*then)?;
                self.block(*otherwise)
            }
            Terminator::Return(value) => {
                let ty = match value {
                    Some(value) => self.operand(value)?,
                    None => Ty::Unit,
                };
                if value.is_some() && ty == Ty::Unit {
                    return Err("returns `()` as a value".into());
                }
                if ty != self.function.ret {
                    return Err(format!(
                        "returns a `{ty}` from a function returning `{}`",
                        self.function.ret
                    ));
                }
                Ok(())
            }
            Terminator::Trap(..) | Terminator::Unreachable => Ok(()),
        }
    }

    fn block(&self, block: BlockId) -> Result<(), String> {
        if (block.0 as usize) < self.function.blocks.len() {
            Ok(())
        } else {
            Err(format!("goes to bb{}, which does not exist", block.0))
        }
    }

    fn local(&self, operand: Operand) -> Result<Ty, String> {
        self.operand(&operand)
    }

    fn operand(&self, operand: &Operand) -> Result<Ty, String> {
        match operand {
            Operand::Local(local) => self
                .function
                .local_ty(*local)
                .ok_or_else(|| format!("uses _{}, which does not exist", local.0)),
            Operand::Const(Const::Int(value, ty)) if !ty.contains(*value) => {
                Err(format!("has the constant {value}, outside `{}`", ty.name()))
            }
            Operand::Const(value) => Ok(value.ty()),
        }
    }

    /// The type of a well-formed value.
    fn value(&self, value: &Value) -> Result<Ty, String> {
        match value {
            Value::Use(operand) => self.operand(operand),
            Value::Unary(op, operand) => {
                let ty = self.operand(operand)?;
                let valid = match op {
                    UnaryOp::Neg => matches!(ty, Ty::Int(int) if int.is_signed()) || ty.is_float(),
                    UnaryOp::Not => ty == Ty::Bool,
                    UnaryOp::BitNot => matches!(ty, Ty::Int(_)),
                    UnaryOp::Trunc => ty.is_float(),
                };
                if valid {
                    Ok(ty)
                } else {
                    Err(format!("applies {op:?} to a `{ty}`"))
                }
            }
            Value::Binary(op, lhs, rhs) => {
                let ty = self.operand(lhs)?;
                let other = self.operand(rhs)?;
                if ty != other {
                    return Err(format!("applies {op:?} to a `{ty}` and a `{other}`"));
                }
                let int = matches!(ty, Ty::Int(_));
                let valid = match op {
                    BinaryOp::Add
                    | BinaryOp::Sub
                    | BinaryOp::Mul
                    | BinaryOp::Div
                    | BinaryOp::Rem => int || ty.is_float(),
                    BinaryOp::BitAnd | BinaryOp::BitOr => int || ty == Ty::Bool,
                    BinaryOp::BitXor | BinaryOp::Shl | BinaryOp::Shr => int,
                    BinaryOp::Eq | BinaryOp::Ne => ty != Ty::Unit,
                    BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge => {
                        int || ty.is_float() || ty == Ty::Char
                    }
                };
                if !valid {
                    return Err(format!("applies {op:?} to `{ty}`"));
                }
                Ok(if op.is_comparison() { Ty::Bool } else { ty })
            }
            Value::Overflows(op, lhs, rhs) => {
                let ty = self.operand(lhs)?;
                let other = self.operand(rhs)?;
                if ty != other || !matches!(ty, Ty::Int(_)) {
                    let op = match op {
                        CheckedOp::Add => "add",
                        CheckedOp::Sub => "sub",
                        CheckedOp::Mul => "mul",
                    };
                    return Err(format!(
                        "tests the overflow of {op} on a `{ty}` and a `{other}`"
                    ));
                }
                Ok(Ty::Bool)
            }
            Value::Convert(operand, to) => {
                let from = self.operand(operand)?;
                let int = |ty: Ty| matches!(ty, Ty::Int(_));
                let valid = from == *to && from != Ty::Unit
                    || int(from) && (int(*to) || to.is_float())
                    || from.is_float() && (int(*to) || to.is_float())
                    || from == Ty::Char && int(*to);
                if valid {
                    Ok(*to)
                } else {
                    Err(format!("converts a `{from}` to `{to}`"))
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Block, FuncId, IntTy, Local, Location, Trap};

    const I32: Ty = Ty::Int(IntTy::I32);

    fn main(blocks: Vec<Block>, locals: Vec<Ty>) -> Program {
        Program {
            file: "t.pgr".into(),
            functions: vec![Function {
                name: "main".into(),
                params: 0,
                ret: Ty::Unit,
                locals,
                blocks,
            }],
            main: FuncId(0),
        }
    }

    fn block(insts: Vec<Inst>, terminator: Terminator) -> Block {
        Block { insts, terminator }
    }

    fn local(index: u32) -> Operand {
        Operand::Local(Local(index))
    }

    fn int(value: i128) -> Operand {
        Operand::Const(Const::Int(value, IntTy::I32))
    }

    fn problem(program: &Program) -> String {
        validate(program)
            .map_err(|invalid| invalid.to_string())
            .err()
            .unwrap_or_default()
    }

    #[test]
    fn a_well_formed_program_is_valid() {
        let program = main(
            vec![
                block(
                    vec![
                        Inst::Assign(Local(0), Value::Overflows(CheckedOp::Add, int(1), int(2))),
                        Inst::Assign(Local(1), Value::Binary(BinaryOp::Add, int(1), int(2))),
                        Inst::Assign(Local(2), Value::Convert(local(1), Ty::F64)),
                        Inst::Print(local(2)),
                        Inst::PrintNewline,
                    ],
                    Terminator::Branch {
                        cond: local(0),
                        then: BlockId(1),
                        otherwise: BlockId(2),
                    },
                ),
                block(
                    Vec::new(),
                    Terminator::Trap(Trap::IntegerOverflow, Location { line: 1, column: 1 }),
                ),
                block(Vec::new(), Terminator::Return(None)),
            ],
            vec![Ty::Bool, I32, Ty::F64],
        );
        assert_eq!(validate(&program), Ok(()));
    }

    #[test]
    fn broken_invariants_are_found() {
        let ret = |insts, locals| main(vec![block(insts, Terminator::Return(None))], locals);
        for (program, expected) in [
            (
                ret(
                    vec![Inst::Assign(Local(0), Value::Use(int(1)))],
                    vec![Ty::Bool],
                ),
                "invalid PIR in `main`, bb0: assigns a `i32` to _0, a `bool`",
            ),
            (
                ret(vec![Inst::Print(local(3))], vec![]),
                "invalid PIR in `main`, bb0: uses _3, which does not exist",
            ),
            (
                ret(
                    vec![Inst::Assign(
                        Local(0),
                        Value::Binary(BinaryOp::Add, int(1), Operand::Const(Const::F64(0))),
                    )],
                    vec![I32],
                ),
                "invalid PIR in `main`, bb0: applies Add to a `i32` and a `f64`",
            ),
            (
                ret(
                    vec![Inst::Assign(
                        Local(0),
                        Value::Unary(UnaryOp::Neg, Operand::Const(Const::Int(1, IntTy::U8))),
                    )],
                    vec![Ty::Int(IntTy::U8)],
                ),
                "invalid PIR in `main`, bb0: applies Neg to a `u8`",
            ),
            (
                ret(
                    vec![Inst::Assign(
                        Local(0),
                        Value::Use(Operand::Const(Const::Int(300, IntTy::U8))),
                    )],
                    vec![Ty::Int(IntTy::U8)],
                ),
                "invalid PIR in `main`, bb0: has the constant 300, outside `u8`",
            ),
            (
                ret(
                    vec![Inst::Assign(
                        Local(0),
                        Value::Convert(Operand::Const(Const::Bool(true)), I32),
                    )],
                    vec![I32],
                ),
                "invalid PIR in `main`, bb0: converts a `bool` to `i32`",
            ),
            (
                ret(vec![Inst::Print(Operand::Const(Const::Unit))], vec![]),
                "invalid PIR in `main`, bb0: prints `()`",
            ),
            (
                ret(vec![], vec![Ty::Unit]),
                "invalid PIR in `main`: _0 has the type `()`",
            ),
            (
                main(vec![block(vec![], Terminator::Goto(BlockId(4)))], vec![]),
                "invalid PIR in `main`, bb0: goes to bb4, which does not exist",
            ),
            (
                main(
                    vec![block(
                        vec![],
                        Terminator::Branch {
                            cond: int(1),
                            then: BlockId(0),
                            otherwise: BlockId(0),
                        },
                    )],
                    vec![],
                ),
                "invalid PIR in `main`, bb0: branches on a `i32`",
            ),
            (
                main(
                    vec![block(vec![], Terminator::Return(Some(int(1))))],
                    vec![],
                ),
                "invalid PIR in `main`, bb0: returns a `i32` from a function returning `()`",
            ),
            (main(vec![], vec![]), "invalid PIR in `main`: no blocks"),
        ] {
            assert_eq!(problem(&program), expected);
        }
    }

    #[test]
    fn calls_match_their_callees() {
        let callee = Function {
            name: "f".into(),
            params: 1,
            ret: I32,
            locals: vec![I32],
            blocks: vec![block(Vec::new(), Terminator::Return(Some(local(0))))],
        };
        let mut program = main(
            vec![block(
                vec![Inst::Call {
                    dest: Some(Local(0)),
                    func: FuncId(1),
                    args: vec![int(1)],
                }],
                Terminator::Return(None),
            )],
            vec![I32],
        );
        program.functions.push(callee);
        assert_eq!(validate(&program), Ok(()));
        program.functions[0].blocks[0].insts[0] = Inst::Call {
            dest: None,
            func: FuncId(1),
            args: vec![],
        };
        assert_eq!(
            problem(&program),
            "invalid PIR in `main`, bb0: calls `f` with 0 arguments"
        );
        program.functions[0].blocks[0].insts[0] = Inst::Call {
            dest: None,
            func: FuncId(7),
            args: vec![],
        };
        assert_eq!(
            problem(&program),
            "invalid PIR in `main`, bb0: calls f7, which does not exist"
        );
    }

    #[test]
    fn main_takes_no_parameters_and_returns_nothing() {
        let mut program = main(vec![block(Vec::new(), Terminator::Return(None))], vec![]);
        program.functions[0].ret = I32;
        program.functions[0].blocks[0].terminator = Terminator::Return(Some(int(0)));
        assert_eq!(
            problem(&program),
            "invalid PIR: `main` takes parameters or returns a value"
        );
        program.main = FuncId(3);
        assert_eq!(problem(&program), "invalid PIR: no function f3 for `main`");
    }

    #[test]
    fn function_names_cannot_contain_nul() {
        let mut program = main(vec![block(Vec::new(), Terminator::Return(None))], vec![]);
        program.functions[0].name = "bad\0name".into();
        let error = validate(&program).unwrap_err();
        assert_eq!(error.block, None);
        assert_eq!(error.problem, "a function name contains NUL");
        program.functions[0].name = "quoted \"name\"\né".into();
        assert_eq!(validate(&program), Ok(()));
    }
}
