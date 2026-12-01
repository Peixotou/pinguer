//! The text of PIR, for tests and `pinguer debug pir`. The format is not
//! stable.

use std::fmt;

use crate::{
    BinaryOp, Block, CheckedOp, Const, Function, Inst, Operand, Program, Terminator, UnaryOp, Value,
};

impl fmt::Display for Program {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "program {:?}, main f{}", self.file, self.main.0)?;
        for (index, function) in self.functions.iter().enumerate() {
            writeln!(f)?;
            write!(f, "func f{index} {function}")?;
        }
        Ok(())
    }
}

impl fmt::Display for Function {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}(", self.name)?;
        for (index, ty) in self.param_tys().iter().enumerate() {
            if index > 0 {
                f.write_str(", ")?;
            }
            write!(f, "_{index}: {ty}")?;
        }
        writeln!(f, ") -> {} {{", self.ret)?;
        for (index, ty) in self.locals.iter().enumerate().skip(self.params as usize) {
            writeln!(f, "    _{index}: {ty}")?;
        }
        for (index, block) in self.blocks.iter().enumerate() {
            writeln!(f, "bb{index}:")?;
            write!(f, "{block}")?;
        }
        writeln!(f, "}}")
    }
}

impl fmt::Display for Block {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for inst in &self.insts {
            writeln!(f, "    {inst}")?;
        }
        writeln!(f, "    {}", self.terminator)
    }
}

impl fmt::Display for Inst {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Inst::Assign(local, value) => write!(f, "_{} = {value}", local.0),
            Inst::Call { dest, func, args } => {
                if let Some(dest) = dest {
                    write!(f, "_{} = ", dest.0)?;
                }
                write!(f, "call f{}(", func.0)?;
                list(f, args)?;
                f.write_str(")")
            }
            Inst::Print(operand) => write!(f, "print {operand}"),
            Inst::PrintNewline => f.write_str("print newline"),
        }
    }
}

impl fmt::Display for Terminator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Terminator::Goto(block) => write!(f, "goto bb{}", block.0),
            Terminator::Branch {
                cond,
                then,
                otherwise,
            } => write!(f, "branch {cond}, bb{}, bb{}", then.0, otherwise.0),
            Terminator::Return(None) => f.write_str("return"),
            Terminator::Return(Some(value)) => write!(f, "return {value}"),
            Terminator::Trap(trap, at) => {
                write!(f, "trap {} at {}:{}", trap.name(), at.line, at.column)
            }
            Terminator::Unreachable => f.write_str("unreachable"),
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Use(operand) => write!(f, "{operand}"),
            Value::Unary(op, operand) => write!(f, "{} {operand}", unary(*op)),
            Value::Binary(op, lhs, rhs) => write!(f, "{} {lhs}, {rhs}", binary(*op)),
            Value::Overflows(op, lhs, rhs) => {
                write!(f, "overflows {} {lhs}, {rhs}", checked(*op))
            }
            Value::Convert(operand, ty) => write!(f, "convert {operand} to {ty}"),
        }
    }
}

impl fmt::Display for Operand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Operand::Local(local) => write!(f, "_{}", local.0),
            Operand::Const(value) => write!(f, "{value}"),
        }
    }
}

impl fmt::Display for Const {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Const::Bool(value) => write!(f, "{value}"),
            Const::Int(value, ty) => write!(f, "{value}_{}", ty.name()),
            Const::F32(bits) => write!(f, "{:?}_f32", f32::from_bits(*bits)),
            Const::F64(bits) => write!(f, "{:?}_f64", f64::from_bits(*bits)),
            Const::Char(value) => write!(f, "{value:?}"),
            Const::Str(value) => write!(f, "{value:?}"),
            Const::Unit => f.write_str("()"),
        }
    }
}

fn list(f: &mut fmt::Formatter<'_>, operands: &[Operand]) -> fmt::Result {
    for (index, operand) in operands.iter().enumerate() {
        if index > 0 {
            f.write_str(", ")?;
        }
        write!(f, "{operand}")?;
    }
    Ok(())
}

fn unary(op: UnaryOp) -> &'static str {
    match op {
        UnaryOp::Neg => "neg",
        UnaryOp::Not => "not",
        UnaryOp::BitNot => "bitnot",
        UnaryOp::Trunc => "trunc",
    }
}

fn binary(op: BinaryOp) -> &'static str {
    match op {
        BinaryOp::Add => "add",
        BinaryOp::Sub => "sub",
        BinaryOp::Mul => "mul",
        BinaryOp::Div => "div",
        BinaryOp::Rem => "rem",
        BinaryOp::BitAnd => "and",
        BinaryOp::BitOr => "or",
        BinaryOp::BitXor => "xor",
        BinaryOp::Shl => "shl",
        BinaryOp::Shr => "shr",
        BinaryOp::Eq => "eq",
        BinaryOp::Ne => "ne",
        BinaryOp::Lt => "lt",
        BinaryOp::Le => "le",
        BinaryOp::Gt => "gt",
        BinaryOp::Ge => "ge",
    }
}

fn checked(op: CheckedOp) -> &'static str {
    match op {
        CheckedOp::Add => "add",
        CheckedOp::Sub => "sub",
        CheckedOp::Mul => "mul",
    }
}

#[cfg(test)]
mod tests {
    use crate::*;

    #[test]
    fn programs_render_one_function_after_another() {
        let int = Ty::Int(IntTy::I64);
        let x = || Operand::Local(Local(0));
        let square = Function {
            name: "square".into(),
            params: 1,
            ret: int,
            locals: vec![int, Ty::Bool, int],
            blocks: vec![
                Block {
                    insts: vec![Inst::Assign(
                        Local(1),
                        Value::Overflows(CheckedOp::Mul, x(), x()),
                    )],
                    terminator: Terminator::Branch {
                        cond: Operand::Local(Local(1)),
                        then: BlockId(1),
                        otherwise: BlockId(2),
                    },
                },
                Block {
                    insts: Vec::new(),
                    terminator: Terminator::Trap(
                        Trap::IntegerOverflow,
                        Location {
                            line: 2,
                            column: 14,
                        },
                    ),
                },
                Block {
                    insts: vec![Inst::Assign(
                        Local(2),
                        Value::Binary(BinaryOp::Mul, x(), x()),
                    )],
                    terminator: Terminator::Return(Some(Operand::Local(Local(2)))),
                },
            ],
        };
        let main = Function {
            name: "main".into(),
            params: 0,
            ret: Ty::Unit,
            locals: vec![int],
            blocks: vec![Block {
                insts: vec![
                    Inst::Call {
                        dest: Some(Local(0)),
                        func: FuncId(0),
                        args: vec![Operand::Const(Const::Int(-3, IntTy::I64))],
                    },
                    Inst::Print(Operand::Local(Local(0))),
                    Inst::Print(Operand::Const(Const::Str("\u{e9}\n".into()))),
                    Inst::Print(Operand::Const(Const::F32(0.5f32.to_bits()))),
                    Inst::PrintNewline,
                ],
                terminator: Terminator::Return(None),
            }],
        };
        let program = Program {
            file: "main.pgr".into(),
            functions: vec![square, main],
            main: FuncId(1),
        };
        let expected = r#"program "main.pgr", main f1

func f0 square(_0: i64) -> i64 {
    _1: bool
    _2: i64
bb0:
    _1 = overflows mul _0, _0
    branch _1, bb1, bb2
bb1:
    trap integer overflow at 2:14
bb2:
    _2 = mul _0, _0
    return _2
}

func f1 main() -> () {
    _0: i64
bb0:
    _0 = call f0(-3_i64)
    print _0
    print "é\n"
    print 0.5_f32
    print newline
    return
}
"#;
        assert_eq!(program.to_string(), expected);
    }

    #[test]
    fn constants_render_with_their_types() {
        let text = |value: Const| value.to_string();
        assert_eq!(text(Const::Bool(true)), "true");
        assert_eq!(text(Const::Int(255, IntTy::U8)), "255_u8");
        assert_eq!(text(Const::F64((-0.0f64).to_bits())), "-0.0_f64");
        assert_eq!(text(Const::F64(f64::NAN.to_bits())), "NaN_f64");
        assert_eq!(text(Const::Char('\'')), r"'\''");
        assert_eq!(text(Const::Unit), "()");
        let value = Value::Convert(Operand::Const(Const::Int(1, IntTy::I32)), Ty::F64);
        assert_eq!(value.to_string(), "convert 1_i32 to f64");
        let value = Value::Unary(UnaryOp::Trunc, Operand::Local(Local(3)));
        assert_eq!(value.to_string(), "trunc _3");
    }
}
