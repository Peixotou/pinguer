//! Functions: an `entry` block with the allocas of the locals, then one
//! LLVM block per PIR block.

use std::fmt::Write;

use pinguer_ir as ir;

use crate::Module;

/// The LLVM name of the function at `index`.
pub(crate) fn name(index: usize, function: &ir::Function) -> String {
    let name = format!("f{index}.{}", function.name);
    if name
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || b"-.$_".contains(&byte))
    {
        format!("@{name}")
    } else {
        format!("@{}", crate::quoted(&name))
    }
}

/// Appends the definition of `function`, the function at `index`, to
/// `out`.
pub(crate) fn emit(
    module: &mut Module,
    program: &ir::Program,
    index: usize,
    function: &ir::Function,
    out: &mut String,
) {
    let mut emitter = Emitter {
        module,
        program,
        function,
        body: String::new(),
        next: 0,
    };
    let params: Vec<String> = function
        .param_tys()
        .iter()
        .enumerate()
        .map(|(param, &ty)| format!("{} %a{param}", llvm_ty(ty)))
        .collect();
    let _ = writeln!(
        out,
        "define internal {} {}({}) #0 {{",
        llvm_ty(function.ret),
        name(index, function),
        params.join(", ")
    );
    out.push_str("entry:\n");
    for (local, &ty) in function.locals.iter().enumerate() {
        let _ = writeln!(out, "  %l{local} = alloca {}", llvm_ty(ty));
    }
    for (param, &ty) in function.param_tys().iter().enumerate() {
        let _ = writeln!(out, "  store {} %a{param}, ptr %l{param}", llvm_ty(ty));
    }
    out.push_str("  br label %bb0\n");
    for (block, code) in function.blocks.iter().enumerate() {
        let _ = writeln!(emitter.body, "bb{block}:");
        for inst in &code.insts {
            emitter.inst(inst);
        }
        emitter.terminator(&code.terminator);
    }
    out.push_str(&emitter.body);
    out.push_str("}\n\n");
}

/// The LLVM type of a PIR type; `void` for `()`.
pub(crate) fn llvm_ty(ty: ir::Ty) -> String {
    match ty {
        ir::Ty::Bool => "i1".into(),
        ir::Ty::Int(int) => format!("i{}", int.bits()),
        ir::Ty::F32 => "float".into(),
        ir::Ty::F64 => "double".into(),
        ir::Ty::Char => "i32".into(),
        ir::Ty::Str => "{ ptr, i64 }".into(),
        ir::Ty::Unit => "void".into(),
    }
}

/// Emits the body of one function.
pub(crate) struct Emitter<'a> {
    pub(crate) module: &'a mut Module,
    program: &'a ir::Program,
    function: &'a ir::Function,
    /// The blocks emitted so far.
    pub(crate) body: String,
    /// The number of the next temporary, `%t<next>`.
    next: usize,
}

impl Emitter<'_> {
    /// A new temporary.
    pub(crate) fn temp(&mut self) -> String {
        let temp = format!("%t{}", self.next);
        self.next += 1;
        temp
    }

    /// Appends an instruction.
    pub(crate) fn line(&mut self, args: std::fmt::Arguments<'_>) {
        let _ = writeln!(self.body, "  {args}");
    }

    /// The type of an operand.
    pub(crate) fn ty(&self, operand: &ir::Operand) -> ir::Ty {
        self.function
            .operand_ty(operand)
            .expect("a valid operand has a type")
    }

    /// The LLVM value of an operand, loading a local.
    pub(crate) fn operand(&mut self, operand: &ir::Operand) -> String {
        match operand {
            ir::Operand::Local(local) => {
                let ty = llvm_ty(self.ty(operand));
                let temp = self.temp();
                self.line(format_args!("{temp} = load {ty}, ptr %l{}", local.0));
                temp
            }
            ir::Operand::Const(value) => self.constant(value),
        }
    }

    /// The LLVM text of a constant.
    fn constant(&mut self, value: &ir::Const) -> String {
        match value {
            ir::Const::Bool(value) => value.to_string(),
            ir::Const::Int(value, int) => signed(*value, int.bits()).to_string(),
            ir::Const::F32(bits) => {
                format!("0x{:016X}", f64::from(f32::from_bits(*bits)).to_bits())
            }
            ir::Const::F64(bits) => format!("0x{bits:016X}"),
            ir::Const::Char(value) => u32::from(*value).to_string(),
            ir::Const::Str(value) => {
                let index = self.module.string(value);
                format!("{{ ptr @.str.{index}, i64 {} }}", value.len())
            }
            ir::Const::Unit => panic!("`()` has no value in valid PIR"),
        }
    }

    /// The pointer and the length of a string operand.
    pub(crate) fn string_parts(&mut self, operand: &ir::Operand) -> (String, String) {
        if let ir::Operand::Const(ir::Const::Str(value)) = operand {
            let index = self.module.string(value);
            return (format!("@.str.{index}"), value.len().to_string());
        }
        let string = self.operand(operand);
        let (data, len) = (self.temp(), self.temp());
        self.line(format_args!(
            "{data} = extractvalue {{ ptr, i64 }} {string}, 0"
        ));
        self.line(format_args!(
            "{len} = extractvalue {{ ptr, i64 }} {string}, 1"
        ));
        (data, len)
    }

    fn inst(&mut self, inst: &ir::Inst) {
        match inst {
            ir::Inst::Assign(local, value) => {
                let ty = llvm_ty(self.function.locals[local.0 as usize]);
                let value = self.value(value);
                self.line(format_args!("store {ty} {value}, ptr %l{}", local.0));
            }
            ir::Inst::Call { dest, func, args } => {
                let callee = self
                    .program
                    .function(*func)
                    .expect("a valid call names a function");
                let args: Vec<String> = args
                    .iter()
                    .map(|arg| {
                        let ty = llvm_ty(self.ty(arg));
                        format!("{ty} {}", self.operand(arg))
                    })
                    .collect();
                let call = format!(
                    "call {} {}({})",
                    llvm_ty(callee.ret),
                    name(func.0 as usize, callee),
                    args.join(", ")
                );
                match dest {
                    Some(dest) => {
                        let temp = self.temp();
                        self.line(format_args!("{temp} = {call}"));
                        let ty = llvm_ty(callee.ret);
                        self.line(format_args!("store {ty} {temp}, ptr %l{}", dest.0));
                    }
                    None => self.line(format_args!("{call}")),
                }
            }
            ir::Inst::Print(operand) => self.print(operand),
            ir::Inst::PrintNewline => {
                self.line(format_args!("call void @pinguer_rt_print_newline()"))
            }
        }
    }

    /// Prints an operand with the runtime function of its type, converted
    /// as ABI.md §5.1 requires.
    fn print(&mut self, operand: &ir::Operand) {
        let ty = self.ty(operand);
        if ty == ir::Ty::Str {
            let (data, len) = self.string_parts(operand);
            self.line(format_args!(
                "call void @pinguer_rt_print_str(ptr {data}, i64 {len})"
            ));
            return;
        }
        let value = self.operand(operand);
        match ty {
            ir::Ty::Bool => {
                let byte = self.temp();
                self.line(format_args!("{byte} = zext i1 {value} to i8"));
                self.line(format_args!(
                    "call void @pinguer_rt_print_bool(i8 zeroext {byte})"
                ));
            }
            ir::Ty::Int(int) => {
                let function = if int.is_signed() { "i64" } else { "u64" };
                let wide = if int.bits() == 64 {
                    value
                } else {
                    let extend = if int.is_signed() { "sext" } else { "zext" };
                    let wide = self.temp();
                    self.line(format_args!(
                        "{wide} = {extend} i{} {value} to i64",
                        int.bits()
                    ));
                    wide
                };
                self.line(format_args!(
                    "call void @pinguer_rt_print_{function}(i64 {wide})"
                ));
            }
            ir::Ty::F32 => self.line(format_args!(
                "call void @pinguer_rt_print_f32(float {value})"
            )),
            ir::Ty::F64 => self.line(format_args!(
                "call void @pinguer_rt_print_f64(double {value})"
            )),
            ir::Ty::Char => self.line(format_args!(
                "call void @pinguer_rt_print_char(i32 {value})"
            )),
            ir::Ty::Str | ir::Ty::Unit => panic!("`{ty}` printed in valid PIR"),
        }
    }

    fn terminator(&mut self, terminator: &ir::Terminator) {
        match terminator {
            ir::Terminator::Goto(block) => self.line(format_args!("br label %bb{}", block.0)),
            ir::Terminator::Branch {
                cond,
                then,
                otherwise,
            } => {
                let cond = self.operand(cond);
                self.line(format_args!(
                    "br i1 {cond}, label %bb{}, label %bb{}",
                    then.0, otherwise.0
                ));
            }
            ir::Terminator::Return(None) => self.line(format_args!("ret void")),
            ir::Terminator::Return(Some(value)) => {
                let ty = llvm_ty(self.ty(value));
                let value = self.operand(value);
                self.line(format_args!("ret {ty} {value}"));
            }
            ir::Terminator::Trap(trap, at) => {
                let file = &self.program.file;
                self.line(format_args!(
                    "call void @pinguer_rt_trap(i32 {}, ptr @.file, i64 {}, i32 {}, i32 {})",
                    trap.code(),
                    file.len(),
                    at.line,
                    at.column
                ));
                self.line(format_args!("unreachable"));
            }
            ir::Terminator::Unreachable => self.line(format_args!("unreachable")),
        }
    }

    /// Computes a value and returns the LLVM value holding it.
    fn value(&mut self, value: &ir::Value) -> String {
        match value {
            ir::Value::Use(operand) => self.operand(operand),
            ir::Value::Unary(op, operand) => self.unary(*op, operand),
            ir::Value::Binary(op, lhs, rhs) => self.binary(*op, lhs, rhs),
            ir::Value::Overflows(op, lhs, rhs) => self.overflows(*op, lhs, rhs),
            ir::Value::Convert(operand, to) => self.convert(operand, *to),
        }
    }
}

/// `value`, an integer of `bits` bits, as the signed decimal of its bits,
/// which is how LLVM reads integer constants of every width.
pub(crate) fn signed(value: i128, bits: u32) -> i128 {
    let modulus = 1i128 << bits;
    let value = value.rem_euclid(modulus);
    if value >= modulus / 2 {
        value - modulus
    } else {
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integer_constants_are_signed_decimals_of_their_bits() {
        assert_eq!(signed(255, 8), -1);
        assert_eq!(signed(127, 8), 127);
        assert_eq!(signed(-128, 8), -128);
        assert_eq!(signed(i128::from(u64::MAX), 64), -1);
        assert_eq!(signed(i128::from(i64::MIN), 64), i128::from(i64::MIN));
        assert_eq!(signed(40_000, 16), 40_000 - 65_536);
    }

    #[test]
    fn types_map_as_the_abi_says() {
        let int = |int| llvm_ty(ir::Ty::Int(int));
        assert_eq!(int(ir::IntTy::U8), "i8");
        assert_eq!(int(ir::IntTy::I64), "i64");
        assert_eq!(llvm_ty(ir::Ty::Bool), "i1");
        assert_eq!(llvm_ty(ir::Ty::Char), "i32");
        assert_eq!(llvm_ty(ir::Ty::Str), "{ ptr, i64 }");
        assert_eq!(llvm_ty(ir::Ty::Unit), "void");
    }
}
