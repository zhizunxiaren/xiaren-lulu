//! Lulu 语言：词法、语法、求值。资产求值后得到一组“部件描述”（PartSpec），
//! 其中只有形状、材料和组合方式；质量、连接、行为都由模拟核心推导。
//! 坐标沿用 OpenSCAD 习惯（z 向上），在 `emit` 处统一换成引擎坐标（y 向上）。
use std::collections::HashMap;
use std::sync::Arc;

use crate::base::math::*;
use crate::content::carve;
use crate::content::geom::{self, Shape};
use crate::content::matter::*;
use crate::content::pool::Pool;

#[derive(Debug, Clone)]
pub struct Error {
    pub file: String,
    pub line: u32,
    pub msg: String,
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}:{} {}", self.file, self.line, self.msg)
    }
}
pub type Res<T> = Result<T, Error>;

// ───────────── 词法 ─────────────
#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64),
    Str(String),
    Id(String),
    Op(&'static str),
    Eof,
}
impl std::fmt::Display for Tok {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Tok::Num(n) => write!(f, "`{n}`"),
            Tok::Str(s) => write!(f, "文字 \"{s}\""),
            Tok::Id(s) => write!(f, "`{s}`"),
            Tok::Op(s) => write!(f, "`{s}`"),
            Tok::Eof => write!(f, "文件结尾"),
        }
    }
}
const OPS: &[&str] = &[
    "->", "<=", ">=", "==", "!=", "&&", "||", "{", "}", "(", ")", "[", "]", ";", ",", ":", "?", "=", "<", ">", "+",
    "-", "*", "/", "%", "!",
];

fn lex(src: &str, file: &str) -> Res<Vec<(Tok, u32)>> {
    let c: Vec<char> = src.chars().collect();
    let (mut i, mut line, mut out) = (0, 1u32, vec![]);
    let err = |line, msg: String| Err(Error { file: file.into(), line, msg });
    'main: while i < c.len() {
        let ch = c[i];
        if ch == '\n' {
            line += 1;
            i += 1;
        } else if ch.is_whitespace() {
            i += 1;
        } else if ch == '/' && c.get(i + 1) == Some(&'/') {
            while i < c.len() && c[i] != '\n' {
                i += 1;
            }
        } else if ch == '/' && c.get(i + 1) == Some(&'*') {
            i += 2;
            while i + 1 < c.len() && !(c[i] == '*' && c[i + 1] == '/') {
                if c[i] == '\n' {
                    line += 1;
                }
                i += 1;
            }
            i += 2;
        } else if ch == '"' {
            let start = line;
            let mut s = String::new();
            i += 1;
            loop {
                match c.get(i) {
                    None => return err(start, "字符串没有结束引号".into()),
                    Some('"') => break,
                    Some(&x) => {
                        if x == '\n' {
                            line += 1;
                        }
                        s.push(x);
                        i += 1;
                    }
                }
            }
            i += 1;
            out.push((Tok::Str(s), start));
        } else if ch.is_ascii_digit() || (ch == '.' && c.get(i + 1).is_some_and(|x| x.is_ascii_digit())) {
            let s0 = i;
            while i < c.len()
                && (c[i].is_ascii_digit() || c[i] == '.' || c[i] == 'e' || (c[i] == '-' && c[i - 1] == 'e'))
            {
                i += 1;
            }
            let s: String = c[s0..i].iter().collect();
            match s.parse() {
                Ok(v) => out.push((Tok::Num(v), line)),
                Err(_) => return err(line, format!("数字写错了：{s}")),
            }
        } else if ch.is_alphabetic() || ch == '_' || ch == '$' {
            let s0 = i;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_' || c[i] == '$') {
                i += 1;
            }
            out.push((Tok::Id(c[s0..i].iter().collect()), line));
        } else {
            for op in OPS {
                let o: Vec<char> = op.chars().collect();
                if c[i..].starts_with(&o) {
                    out.push((Tok::Op(op), line));
                    i += o.len();
                    continue 'main;
                }
            }
            return err(line, format!("不认识的字符：{ch}"));
        }
    }
    out.push((Tok::Eof, line));
    Ok(out)
}

// ───────────── 语法树 ─────────────
#[derive(Debug, Clone)]
pub enum Expr {
    Num(f64),
    Str(String),
    List(Vec<Expr>),
    Range(Box<Expr>, Option<Box<Expr>>, Box<Expr>),
    Var(String, u32),
    Un(&'static str, Box<Expr>),
    Bin(&'static str, Box<Expr>, Box<Expr>),
    Tern(Box<Expr>, Box<Expr>, Box<Expr>),
    Index(Box<Expr>, Box<Expr>),
    Call(String, Vec<Arg>, u32),
}
#[derive(Debug, Clone)]
pub struct Arg {
    name: Option<String>,
    e: Expr,
}
#[derive(Debug, Clone)]
pub enum Stmt {
    Assign(String, Expr),
    Call { name: String, args: Vec<Arg>, child: Option<Box<Stmt>>, line: u32 },
    Block(Vec<Stmt>),
    For(String, Expr, Box<Stmt>),
    If(Expr, Box<Stmt>, Option<Box<Stmt>>),
    /// 这一句写在第几行，出错时好说清楚
    On(u32, Box<Stmt>),
}
#[derive(Debug, Clone)]
pub struct Asset {
    pub name: String,
    pub title: String,
    params: Vec<(String, Option<Expr>)>,
    body: Stmt,
    file: String,
}
type Terms = Vec<(String, f64)>;
#[derive(Clone)]
struct Block {
    name: String,
    title: String,
    fields: Vec<(String, Expr, u32)>,
    eq: Option<(Terms, Terms)>,
    line: u32,
}

struct Parser<'a> {
    t: Vec<(Tok, u32)>,
    i: usize,
    file: &'a str,
}
impl Parser<'_> {
    fn line(&self) -> u32 {
        self.t[self.i].1
    }
    fn err<T>(&self, msg: impl Into<String>) -> Res<T> {
        Err(Error { file: self.file.into(), line: self.line(), msg: msg.into() })
    }
    fn peek(&self) -> &Tok {
        &self.t[self.i].0
    }
    fn next(&mut self) -> Tok {
        let t = self.t[self.i].0.clone();
        if self.i + 1 < self.t.len() {
            self.i += 1;
        }
        t
    }
    fn is(&self, op: &str) -> bool {
        matches!(self.peek(), Tok::Op(o) if *o == op)
    }
    fn eat(&mut self, op: &str) -> bool {
        let y = self.is(op);
        if y {
            self.next();
        }
        y
    }
    fn want(&mut self, op: &str) -> Res<()> {
        if self.eat(op) {
            Ok(())
        } else {
            self.err(format!("这里应该是 `{op}`，实际是{}", self.peek()))
        }
    }
    fn ident(&mut self) -> Res<String> {
        match self.next() {
            Tok::Id(s) => Ok(s),
            t => {
                self.i -= 1;
                self.err(format!("这里应该是名字，实际是{t}"))
            }
        }
    }
    fn opt_title(&mut self, name: &str) -> String {
        if let Tok::Str(s) = self.peek().clone() {
            self.next();
            s
        } else {
            name.into()
        }
    }
    fn expr(&mut self) -> Res<Expr> {
        let c = self.bin(0)?;
        if self.eat("?") {
            let a = self.expr()?;
            self.want(":")?;
            let b = self.expr()?;
            return Ok(Expr::Tern(c.into(), a.into(), b.into()));
        }
        Ok(c)
    }
    fn bin(&mut self, lv: usize) -> Res<Expr> {
        const L: &[&[&str]] =
            &[&["||"], &["&&"], &["==", "!="], &["<", ">", "<=", ">="], &["+", "-"], &["*", "/", "%"]];
        if lv == L.len() {
            return self.unary();
        }
        let mut a = self.bin(lv + 1)?;
        while let Some(op) = L[lv].iter().copied().find(|o| self.is(o)) {
            self.next();
            let b = self.bin(lv + 1)?;
            a = Expr::Bin(op, a.into(), b.into());
        }
        Ok(a)
    }
    fn unary(&mut self) -> Res<Expr> {
        for op in ["-", "!"] {
            if self.eat(op) {
                return Ok(Expr::Un(op, self.unary()?.into()));
            }
        }
        let mut e = self.atom()?;
        while self.eat("[") {
            let i = self.expr()?;
            self.want("]")?;
            e = Expr::Index(e.into(), i.into());
        }
        Ok(e)
    }
    fn atom(&mut self) -> Res<Expr> {
        let line = self.line();
        Ok(match self.next() {
            Tok::Num(n) => Expr::Num(n),
            Tok::Str(s) => Expr::Str(s),
            Tok::Id(s) => {
                if self.is("(") {
                    Expr::Call(s, self.args()?, line)
                } else {
                    Expr::Var(s, line)
                }
            }
            Tok::Op("(") => {
                let e = self.expr()?;
                self.want(")")?;
                e
            }
            Tok::Op("[") => {
                if self.eat("]") {
                    return Ok(Expr::List(vec![]));
                }
                let a = self.expr()?;
                if self.eat(":") {
                    let b = self.expr()?;
                    let r = if self.eat(":") {
                        Expr::Range(a.into(), Some(b.into()), self.expr()?.into())
                    } else {
                        Expr::Range(a.into(), None, b.into())
                    };
                    self.want("]")?;
                    return Ok(r);
                }
                let mut v = vec![a];
                while self.eat(",") {
                    v.push(self.expr()?);
                }
                self.want("]")?;
                Expr::List(v)
            }
            t => {
                self.i -= 1;
                return self.err(format!("表达式写错了，这里不能是{t}"));
            }
        })
    }
    fn args(&mut self) -> Res<Vec<Arg>> {
        self.want("(")?;
        let mut v = vec![];
        while !self.is(")") {
            let named = matches!(self.peek(), Tok::Id(_)) && self.t.get(self.i + 1).map(|t| &t.0) == Some(&Tok::Op("="));
            let name = if named {
                let n = self.ident()?;
                self.next();
                Some(n)
            } else {
                None
            };
            v.push(Arg { name, e: self.expr()? });
            if !self.eat(",") {
                break;
            }
        }
        self.want(")")?;
        Ok(v)
    }
    fn block(&mut self) -> Res<Stmt> {
        self.want("{")?;
        let mut v = vec![];
        while !self.eat("}") {
            v.push(self.stmt()?);
        }
        Ok(Stmt::Block(v))
    }
    /// 一段花括号里的每一句，连同它原来的写法（不管空格、换行和注释）
    fn lines(&mut self) -> Res<Vec<(String, Stmt)>> {
        self.want("{")?;
        let mut v = vec![];
        while !self.eat("}") {
            let a = self.i;
            let s = self.stmt()?;
            v.push((self.t[a..self.i].iter().map(|t| t.0.to_string()).collect(), s));
        }
        Ok(v)
    }
    fn stmt(&mut self) -> Res<Stmt> {
        if self.is("{") {
            return self.block();
        }
        let line = self.line();
        let name = self.ident()?;
        if name == "for" {
            self.want("(")?;
            let v = self.ident()?;
            self.want("=")?;
            let e = self.expr()?;
            self.want(")")?;
            let all = Stmt::For(v, e, self.stmt()?.into());
            return Ok(Stmt::On(line, all.into()));
        }
        if name == "if" {
            self.want("(")?;
            let c = self.expr()?;
            self.want(")")?;
            let a = self.stmt()?;
            let b = if matches!(self.peek(), Tok::Id(s) if s == "else") {
                self.next();
                Some(self.stmt()?.into())
            } else {
                None
            };
            return Ok(Stmt::On(line, Stmt::If(c, a.into(), b).into()));
        }
        if self.eat("=") {
            let e = self.expr()?;
            self.want(";")?;
            return Ok(Stmt::On(line, Stmt::Assign(name, e).into()));
        }
        let args = self.args()?;
        let child = if self.eat(";") { None } else { Some(self.stmt()?.into()) };
        Ok(Stmt::Call { name, args, child, line })
    }
    fn terms(&mut self) -> Res<Terms> {
        let mut v = vec![];
        loop {
            let n = self.ident()?;
            let mut k = 1.0;
            if self.eat("*") {
                match self.next() {
                    Tok::Num(x) => k = x,
                    _ => return self.err("反应式里 `*` 后面要写数字"),
                }
            }
            v.push((n, k));
            if !self.eat("+") {
                return Ok(v);
            }
        }
    }
    fn fields(&mut self) -> Res<Block> {
        let line = self.line();
        let name = self.ident()?;
        let title = self.opt_title(&name);
        self.want("{")?;
        let mut b = Block { name, title, fields: vec![], eq: None, line };
        while !self.eat("}") {
            let l = self.line();
            if self.t.get(self.i + 1).map(|t| &t.0) == Some(&Tok::Op("=")) {
                let k = self.ident()?;
                self.next();
                b.fields.push((k, self.expr()?, l));
            } else {
                let a = self.terms()?;
                self.want("->")?;
                b.eq = Some((a, self.terms()?));
            }
            self.want(";")?;
        }
        Ok(b)
    }
}

// ───────────── 求值 ─────────────
#[derive(Debug, Clone, PartialEq)]
pub enum Val {
    Num(f64),
    Str(Arc<str>),
    List(Arc<Vec<Val>>),
}
impl Val {
    pub fn num(&self) -> Option<f64> {
        if let Val::Num(n) = self {
            Some(*n)
        } else {
            None
        }
    }
    fn vec3(&self) -> Option<Vec3> {
        match self {
            Val::Num(n) => Some(Vec3::splat(*n as f32)),
            Val::List(l) => {
                let g = |i: usize| l.get(i).map_or(Some(0.0), |v| v.num()).map(|x| x as f32);
                Some(vec3(g(0)?, g(1)?, g(2)?))
            }
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Prim {
    Box,
    Cyl,
    Sph,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Fill {
    pub items: Vec<(MatId, f32)>,
    pub open: bool,
    /// 开着的口子：在哪、朝哪喷、半径
    pub vents: Vec<(Vec3, Vec3, f32)>,
}
#[derive(Debug, Clone, PartialEq)]
pub struct PartSpec {
    pub prim: Prim,
    pub pos: Vec3,
    pub rot: Quat,
    /// 盒子为半边长；圆柱为 (下半径, 半高, 下半径)；球为三个半径
    pub size: Vec3,
    pub taper: f32,
    pub mat: MatId,
    pub color: Option<[f32; 3]>,
    pub anchor: bool,
    pub temp: Option<f32>,
    /// 摆放时已经浸湿的程度 0..1
    pub wet: f32,
    pub group: usize,
    pub weld: f32,
    pub fill: Option<Fill>,
    pub battery: bool,
    pub lamp: bool,
    /// 线圈绕了几圈，0 不是线圈
    pub turns: f32,
    /// 挖过的样子。这时 size 是外接盒半边长
    pub cut: Option<Arc<carve::Cut>>,
    pub line: u32,
}
impl PartSpec {
    /// 形状，和要乘上的大小
    pub fn geo(&self) -> (Shape, Vec3) {
        match &self.cut {
            Some(c) => (Shape::Hull(c.hull.clone()), Vec3::ONE),
            None => ((self.prim, self.taper).into(), self.size),
        }
    }
    /// 体积、表面积
    pub fn measure(&self) -> (f32, f32) {
        match &self.cut {
            Some(c) => (c.vol, c.area),
            None => geom::measure(&(self.prim, self.taper).into(), self.size),
        }
    }
    fn solid(&self) -> carve::Solid {
        carve::Solid { prim: self.prim, taper: self.taper, size: self.size, pos: self.pos, rot: self.rot, cut: self.cut.clone() }
    }
}
#[derive(Debug, Clone, PartialEq)]
pub enum JointKind {
    Hinge { axis: Vec3, min: f32, max: f32, powered: Option<f32> },
    Ball,
}
#[derive(Debug, Clone, PartialEq)]
pub struct JointSpec {
    pub kind: JointKind,
    pub parent: usize,
    pub child: usize,
    pub at: Vec3,
}
/// 一根绳子，或者一块布
#[derive(Debug, Clone, PartialEq)]
pub struct SoftSpec {
    pub at: Vec3,
    /// 布的两条边；绳子只用 v，从头到尾
    pub u: Vec3,
    pub v: Vec3,
    /// 布的网眼（米）；0 是绳子
    pub step: f32,
    /// 绳子的半径，布的半个厚度
    pub r: f32,
    /// 绳子实际多长
    pub len: f32,
    /// 中间经过的部件也系住
    pub hold: bool,
    /// 贴地的边钉在地上
    pub peg: bool,
    pub mat: MatId,
    pub color: Option<[f32; 3]>,
    pub temp: Option<f32>,
    pub wet: f32,
}
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Built {
    pub softs: Vec<SoftSpec>,
    pub parts: Vec<PartSpec>,
    pub joints: Vec<JointSpec>,
    pub warnings: Vec<String>,
}
impl Built {
    /// 造出来是不是一样。只在文件里换了行的不算变
    pub fn alike(&self, o: &Built) -> bool {
        let bare = |b: &Built| {
            let mut b = Built { warnings: vec![], ..b.clone() };
            b.parts.iter_mut().for_each(|p| p.line = 0);
            b
        };
        self.parts.len() == o.parts.len() && bare(self) == bare(o)
    }
}
#[derive(Debug, Clone)]
pub struct Placement {
    pub asset: String,
    pub pos: [f32; 2],
    pub z: f32,
    pub yaw: f32,
    pub built: Built,
}
/// 场景里每一句开始时的随机数，按写的字记（同样的第二句另算）
pub type Dice = HashMap<(String, usize), Rng>;

#[derive(Clone)]
struct Ctx {
    m: Mat3,
    p: Vec3,
    mat: Option<MatId>,
    color: Option<[f32; 3]>,
    anchor: bool,
    temp: Option<f32>,
    wet: f32,
    group: usize,
    weld: f32,
    battery: bool,
    lamp: bool,
    turns: f32,
    inside: Option<bool>,
}
impl Ctx {
    fn new() -> Self {
        Ctx {
            m: Mat3::IDENTITY,
            p: Vec3::ZERO,
            mat: None,
            color: None,
            anchor: false,
            temp: None,
            wet: 0.0,
            group: 0,
            weld: 1.0,
            battery: false,
            lamp: false,
            turns: 0.0,
            inside: None,
        }
    }
}
type Env = HashMap<String, Val>;
#[derive(Clone, Copy)]
struct Cavity {
    m: Mat3,
    p: Vec3,
    r: f32,
    h: f32,
    group: usize,
}

/// 地点、人物、任务这类只有字段的定义
#[derive(Debug, Clone)]
pub struct Def {
    pub kind: String,
    pub name: String,
    pub title: String,
    /// 写在哪个文件的第几行
    pub file: String,
    pub line: u32,
    fields: HashMap<String, Val>,
    /// 每个字段写在第几行
    at: HashMap<String, u32>,
}
impl Def {
    /// 写了哪些字段：名字、值、写在第几行，按名字排好
    pub fn fields(&self) -> Vec<(&str, &Val, u32)> {
        let mut v: Vec<_> = self.fields.iter().map(|(k, x)| (k.as_str(), x, self.at[k])).collect();
        v.sort_by_key(|f| f.0);
        v
    }
    pub fn str(&self, k: &str) -> &str {
        match self.fields.get(k) {
            Some(Val::Str(s)) => s,
            _ => "",
        }
    }
    pub fn num(&self, k: &str, d: f32) -> f32 {
        self.fields.get(k).and_then(|v| v.num()).map_or(d, |x| x as f32)
    }
    pub fn nums(&self, k: &str) -> Option<Vec3> {
        self.fields.get(k).and_then(|v| v.vec3())
    }
    /// 一句话或一组话
    pub fn lines(&self, k: &str) -> Vec<String> {
        match self.fields.get(k) {
            Some(Val::Str(s)) => vec![s.to_string()],
            Some(Val::List(l)) => l.iter().filter_map(|v| if let Val::Str(s) = v { Some(s.to_string()) } else { None }).collect(),
            _ => vec![],
        }
    }
}
/// 地形：由一串笔刷依次画成。内容坐标 x 向东、y 向北
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Land {
    pub name: String,
    /// 可活动范围的半边长
    pub bound: f32,
    /// 形状、数值、挖出来的坑里装 pools 的第几种
    pub brushes: Vec<(String, Vec<f32>, u8)>,
    /// 地形里有哪几种液体，第 0 种是湖、河、海里的
    pub pools: Vec<Pool>,
    /// 自然生长的植物和石头
    pub grow: Vec<Grow>,
}
impl Land {
    /// 地形里多一种液体，返回它是第几种
    fn pour(&mut self, p: Pool) -> u8 {
        let n = self.pools.iter().position(|x| *x == p).unwrap_or_else(|| {
            self.pools.push(p);
            self.pools.len() - 1
        });
        n as u8
    }
}
/// 一条生长规则：["资产", "地貌", 每百平方米几株, 最低, 最高, 最陡, 成片程度]
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Grow {
    pub asset: String,
    /// 空字符串表示没有特殊地貌的地方
    pub zone: String,
    pub dense: f32,
    pub low: f32,
    pub high: f32,
    pub steep: f32,
    pub clump: f32,
}
/// 游戏自己的定义种类。引擎只负责解析和检查，不管含义
pub struct Schema {
    /// (种类, 允许写的字段)。字段写 "*" 就是什么都行，由游戏自己查
    pub kinds: &'static [(&'static str, &'static [&'static str])],
    /// (字段, 它引用的种类)，引用的名字必须存在
    pub links: &'static [(&'static str, &'static str)],
}

/// 编译时读到的材料，连写法一起。下一次编译时带上，见 `Program::compile_after`
#[derive(Clone, Default)]
pub struct Kept(Arc<Vec<(String, Block)>>);

pub struct Program {
    /// 新建的世界从哪个随机数起头
    pub seed: u32,
    pub defs: Vec<Def>,
    pub lands: Vec<Land>,
    pub lib: Matter,
    /// 每种材料写在哪个文件的第几行，次序和材料表一样
    pub mats_at: Vec<(String, u32)>,
    pub kept: Kept,
    pub assets: HashMap<String, Arc<Asset>>,
    pub order: Vec<String>,
    funcs: HashMap<String, (Vec<(String, Option<Expr>)>, Expr)>,
    /// (场景名, 文件, 一句句的写法和内容)
    scene: Vec<(String, String, Vec<(String, Stmt)>)>,
    globals: Env,
}

impl Program {
    /// 别的都不变，只换材料表
    pub(crate) fn with_lib(&self, lib: Matter) -> Program {
        let old = self;
        Program {
            seed: old.seed,
            defs: old.defs.clone(),
            lands: old.lands.clone(),
            lib,
            mats_at: old.mats_at.clone(),
            kept: old.kept.clone(),
            assets: old.assets.clone(),
            order: old.order.clone(),
            funcs: old.funcs.clone(),
            scene: old.scene.clone(),
            globals: old.globals.clone(),
        }
    }
}
struct Eval<'a> {
    pg: &'a Program,
    file: String,
    /// 正在算哪一行，自己不知道行号的错误用它
    line: u32,
    out: Built,
    groups: usize,
    cavity: Option<Cavity>,
    rng: Rng,
    depth: u32,
    place: Option<Vec<Placement>>,
}

fn conv(v: Vec3) -> Vec3 {
    vec3(v.x, v.z, -v.y)
}

impl Eval<'_> {
    fn err<T>(&self, line: u32, msg: impl Into<String>) -> Res<T> {
        let line = if line > 0 { line } else { self.line };
        Err(Error { file: self.file.clone(), line, msg: msg.into() })
    }
    fn ev(&mut self, e: &Expr, env: &Env) -> Res<Val> {
        let truthy = |v: &Val| !matches!(v, Val::Num(n) if *n == 0.0);
        let b = |x: bool| Val::Num(x as u8 as f64);
        Ok(match e {
            Expr::Num(n) => Val::Num(*n),
            Expr::Str(s) => Val::Str(s.as_str().into()),
            Expr::List(l) => Val::List(Arc::new(l.iter().map(|x| self.ev(x, env)).collect::<Res<_>>()?)),
            Expr::Range(a, s, z) => {
                let get = |v: Val| v.num().unwrap_or(0.0);
                let (a, z) = (get(self.ev(a, env)?), get(self.ev(z, env)?));
                let s = match s {
                    Some(s) => get(self.ev(s, env)?),
                    None => 1.0,
                };
                if s == 0.0 || (z - a) / s > 5000.0 {
                    return self.err(0, "循环范围无效或太大");
                }
                let n = ((z - a) / s + 1e-6).floor() as i64;
                Val::List(Arc::new((0..=n).map(|i| Val::Num(a + s * i as f64)).collect()))
            }
            Expr::Var(n, line) => {
                if let Some(v) = env.get(n).or_else(|| self.pg.globals.get(n)) {
                    v.clone()
                } else if n == "true" || n == "false" {
                    b(n == "true")
                } else if n == "PI" {
                    Val::Num(std::f64::consts::PI)
                } else if self.pg.lib.find(n).is_some() || KEYWORDS.contains(&n.as_str()) {
                    Val::Str(n.as_str().into())
                } else {
                    return self.err(*line, format!("没有定义变量 `{n}`"));
                }
            }
            Expr::Un(op, a) => match (self.ev(a, env)?, *op) {
                (Val::Num(n), "-") => Val::Num(-n),
                (Val::List(l), "-") => {
                    Val::List(Arc::new(l.iter().map(|v| Val::Num(-v.num().unwrap_or(0.0))).collect()))
                }
                (v, _) => b(!truthy(&v)),
            },
            Expr::Bin(op, x, y) => {
                let x = self.ev(x, env)?;
                if *op == "&&" && !truthy(&x) {
                    return Ok(b(false));
                }
                if *op == "||" && truthy(&x) {
                    return Ok(b(true));
                }
                let y = self.ev(y, env)?;
                match (*op, &x, &y) {
                    ("&&" | "||", _, y) => b(truthy(y)),
                    ("==", _, _) => b(x == y),
                    ("!=", _, _) => b(x != y),
                    (_, Val::Num(p), Val::Num(q)) => match *op {
                        "+" => Val::Num(p + q),
                        "-" => Val::Num(p - q),
                        "*" => Val::Num(p * q),
                        "/" => Val::Num(p / q),
                        "%" => Val::Num(p % q),
                        "<" => b(p < q),
                        ">" => b(p > q),
                        "<=" => b(p <= q),
                        _ => b(p >= q),
                    },
                    ("+" | "-", Val::List(p), Val::List(q)) => Val::List(Arc::new(
                        p.iter()
                            .zip(q.iter())
                            .map(|(a, b)| {
                                let (a, b) = (a.num().unwrap_or(0.0), b.num().unwrap_or(0.0));
                                Val::Num(if *op == "+" { a + b } else { a - b })
                            })
                            .collect(),
                    )),
                    ("*", Val::List(l), Val::Num(k)) | ("*", Val::Num(k), Val::List(l)) => {
                        Val::List(Arc::new(l.iter().map(|v| Val::Num(v.num().unwrap_or(0.0) * k)).collect()))
                    }
                    _ => return self.err(0, format!("`{op}` 不能用在这两个值上")),
                }
            }
            Expr::Tern(c, x, y) => {
                let c = self.ev(c, env)?;
                self.ev(if truthy(&c) { x } else { y }, env)?
            }
            Expr::Index(l, i) => {
                let (l, i) = (self.ev(l, env)?, self.ev(i, env)?);
                match (&l, i.num()) {
                    (Val::List(l), Some(i)) if (i as usize) < l.len() && i >= 0.0 => l[i as usize].clone(),
                    _ => return self.err(0, "下标超出范围"),
                }
            }
            Expr::Call(n, args, line) => {
                let v: Vec<Val> = args.iter().map(|a| self.ev(&a.e, env)).collect::<Res<_>>()?;
                let x = |i: usize| v.get(i).and_then(|v| v.num()).unwrap_or(0.0);
                Val::Num(match n.as_str() {
                    "sin" => x(0).to_radians().sin(),
                    "cos" => x(0).to_radians().cos(),
                    "tan" => x(0).to_radians().tan(),
                    "atan2" => x(0).atan2(x(1)).to_degrees(),
                    "sqrt" => x(0).sqrt(),
                    "abs" => x(0).abs(),
                    "pow" => x(0).powf(x(1)),
                    "floor" => x(0).floor(),
                    "ceil" => x(0).ceil(),
                    "round" => x(0).round(),
                    "min" => v.iter().filter_map(|v| v.num()).fold(f64::INFINITY, f64::min),
                    "max" => v.iter().filter_map(|v| v.num()).fold(f64::NEG_INFINITY, f64::max),
                    "rand" => {
                        let (a, z) = if v.len() < 2 { (0.0, 1.0) } else { (x(0), x(1)) };
                        a + (z - a) * self.rng.f() as f64
                    }
                    "len" => match v.first() {
                        Some(Val::List(l)) => l.len() as f64,
                        _ => 0.0,
                    },
                    _ => {
                        let Some((ps, body)) = self.pg.funcs.get(n) else {
                            return self.err(*line, format!("没有函数 `{n}`"));
                        };
                        let e2 = self.bind(ps, args, env, *line, n)?;
                        self.depth += 1;
                        if self.depth > 60 {
                            return self.err(*line, "函数递归太深");
                        }
                        let r = self.ev(body, &e2);
                        self.depth -= 1;
                        return r;
                    }
                })
            }
        })
    }
    fn bind(&mut self, ps: &[(String, Option<Expr>)], args: &[Arg], env: &Env, line: u32, who: &str) -> Res<Env> {
        let mut e2 = Env::new();
        let mut pos = 0;
        for a in args {
            let v = self.ev(&a.e, env)?;
            let k = match &a.name {
                Some(n) => ps.iter().position(|p| p.0 == *n),
                None => {
                    pos += 1;
                    Some(pos - 1)
                }
            };
            match k.and_then(|k| ps.get(k)) {
                Some(p) => {
                    e2.insert(p.0.clone(), v);
                }
                None => {
                    let known: Vec<_> = ps.iter().map(|p| p.0.as_str()).collect();
                    let n = a.name.clone().unwrap_or_else(|| format!("第 {pos} 个"));
                    return self.err(line, format!("`{who}` 没有参数 {n}，可用：{}", known.join("、")));
                }
            }
        }
        for (n, d) in ps {
            if !e2.contains_key(n) {
                match d {
                    Some(d) => {
                        let v = self.ev(d, &e2)?;
                        e2.insert(n.clone(), v);
                    }
                    None => return self.err(line, format!("`{who}` 缺少参数 {n}")),
                }
            }
        }
        Ok(e2)
    }
    /// 内置模块的参数：按位置或名字取值，拼错的名字会报错
    fn builtin(&mut self, args: &[Arg], names: &[&str], env: &Env, line: u32, who: &str) -> Res<Vec<Option<Val>>> {
        let mut out = vec![None; names.len()];
        let mut pos = 0;
        for a in args {
            let v = self.ev(&a.e, env)?;
            let k = match &a.name {
                Some(n) => names.iter().position(|x| x == n),
                None => {
                    pos += 1;
                    Some(pos - 1).filter(|k| *k < names.len())
                }
            };
            match k {
                Some(k) => out[k] = Some(v),
                None if a.name.as_deref().is_some_and(|n| n.starts_with('$')) => {}
                None => return self.err(line, format!("`{who}` 的参数写错了，可用：{}", names.join("、"))),
            }
        }
        Ok(out)
    }
    fn stmt(&mut self, s: &Stmt, env: &mut Env, cx: &Ctx) -> Res<()> {
        match s {
            Stmt::Assign(n, e) => {
                let v = self.ev(e, env)?;
                env.insert(n.clone(), v);
            }
            Stmt::Block(v) => {
                let mut inner = env.clone();
                for s in v {
                    self.stmt(s, &mut inner, cx)?;
                }
            }
            Stmt::For(n, e, body) => {
                let Val::List(l) = self.ev(e, env)? else {
                    return self.err(0, format!("for 的 `{n}` 需要一个列表或范围"));
                };
                for v in l.iter() {
                    let mut inner = env.clone();
                    inner.insert(n.clone(), v.clone());
                    self.stmt(body, &mut inner, cx)?;
                }
            }
            Stmt::If(c, a, b) => {
                if self.ev(c, env)? != Val::Num(0.0) {
                    self.stmt(a, env, cx)?;
                } else if let Some(b) = b {
                    self.stmt(b, env, cx)?;
                }
            }
            Stmt::On(line, s) => {
                self.line = *line;
                self.stmt(s, env, cx)?;
            }
            Stmt::Call { name, args, child, line } => self.call(name, args, child.as_deref(), *line, env, cx)?,
        }
        Ok(())
    }
    fn call(&mut self, name: &str, args: &[Arg], child: Option<&Stmt>, line: u32, env: &mut Env, cx: &Ctx) -> Res<()> {
        self.line = line;
        let mut c = cx.clone();
        macro_rules! a {
            ($($n:literal),*) => { self.builtin(args, &[$($n),*], env, line, name)? };
        }
        let num = |v: &Option<Val>, d: f32| v.as_ref().and_then(|v| v.num()).map_or(d, |x| x as f32);
        let truth = |v: &Option<Val>| v.as_ref().and_then(|v| v.num()).is_some_and(|x| x != 0.0);
        if let Some(m) = self.pg.lib.find(name) {
            c.mat = Some(m);
            a!();
            return self.child(child, env, &c, line, name);
        }
        match name {
            "translate" => {
                let v = a!("v");
                let Some(t) = v[0].as_ref().and_then(|v| v.vec3()) else {
                    return self.err(line, "translate 需要 [x,y,z]");
                };
                c.p = cx.p + cx.m * t;
            }
            "rotate" => {
                let v = a!("a", "v");
                let q = match (&v[0], &v[1]) {
                    (Some(Val::Num(d)), ax) => Quat::from_axis_angle(
                        ax.as_ref().and_then(|v| v.vec3()).unwrap_or(Vec3::Z).normalize(),
                        (*d as f32).to_radians(),
                    ),
                    (Some(l), _) => {
                        let e = l.vec3().unwrap_or(Vec3::ZERO) * (std::f32::consts::PI / 180.0);
                        Quat::from_rotation_z(e.z) * Quat::from_rotation_y(e.y) * Quat::from_rotation_x(e.x)
                    }
                    _ => return self.err(line, "rotate 需要角度"),
                };
                c.m = cx.m * Mat3::from_quat(q);
            }
            "scale" => {
                let v = a!("v");
                c.m = cx.m * Mat3::from_diagonal(v[0].as_ref().and_then(|v| v.vec3()).unwrap_or(Vec3::ONE));
            }
            "color" => {
                let v = a!("c");
                let k = v[0].as_ref().and_then(|v| v.vec3()).unwrap_or(Vec3::ONE);
                c.color = Some(k.to_array());
            }
            "anchor" => {
                a!();
                c.anchor = true;
            }
            "heat" => c.temp = Some(num(&a!("t")[0], 20.0)),
            "soaked" => c.wet = num(&a!("k")[0], 1.0),
            "weld" => c.weld = num(&a!("k")[0], 1.0),
            "battery" => {
                a!();
                c.battery = true;
            }
            "lamp" => {
                a!();
                c.lamp = true;
            }
            "coil" => c.turns = num(&a!("turns")[0], 100.0).max(0.0),
            "union" => {
                a!();
            }
            "inside" => {
                let v = a!("open");
                c.inside = Some(truth(&v[0]));
            }
            "hinge" | "ball" => {
                let v = a!("at", "axis", "min", "max", "powered");
                let at = v[0].as_ref().and_then(|v| v.vec3()).unwrap_or(Vec3::ZERO);
                self.groups += 1;
                c.group = self.groups;
                let kind = if name == "ball" {
                    JointKind::Ball
                } else {
                    let ax = v[1].as_ref().and_then(|v| v.vec3()).unwrap_or(Vec3::Z);
                    JointKind::Hinge {
                        axis: conv(cx.m * ax).normalize(),
                        min: num(&v[2], -180.0).to_radians(),
                        max: num(&v[3], 180.0).to_radians(),
                        powered: v[4].as_ref().and_then(|v| v.num()).map(|x| (x as f32).to_radians()),
                    }
                };
                self.out.joints.push(JointSpec {
                    kind,
                    parent: cx.group,
                    child: c.group,
                    at: conv(cx.p + cx.m * at),
                });
            }
            "difference" => {
                a!();
                return self.difference(child, env, &c, line);
            }
            "fill" => {
                // fill(材料, kg=…) 可以连写多次，混在同一个容器里
                let v = a!("mat", "kg");
                let Some(cav) = self.cavity else {
                    return self.err(line, "fill 之前要先有容器（tube 或 pot）");
                };
                let mut items = vec![];
                if let Some(Val::Str(s)) = &v[0] {
                    let Some(m) = self.pg.lib.find(s) else {
                        return self.err(line, format!("没有材料 `{s}`"));
                    };
                    items.push((m, num(&v[1], 1.0)));
                }
                let open = c.inside.unwrap_or(false);
                let old = self.out.parts.iter_mut().find(|p| p.fill.is_some() && p.pos.distance(conv(cav.p)) < 1e-3);
                if let Some(o) = old {
                    o.fill.as_mut().unwrap().items.extend(items);
                    return Ok(());
                }
                let mat = items.first().map_or(self.pg.lib.air, |i| i.0);
                c.m = cav.m;
                c.p = cav.p;
                c.group = cav.group;
                c.mat = Some(mat);
                self.emit(Prim::Cyl, vec3(cav.r, cav.h / 2.0, cav.r), 1.0, &c, line)?;
                self.out.parts.last_mut().unwrap().fill = Some(Fill { items, open, vents: vec![] });
                return Ok(());
            }
            // 容器上开一个口子，写在 fill 后面：vent(r=半径, aim=[朝哪喷])，位置用 translate
            "vent" => {
                let v = a!("r", "aim");
                let cav = self.cavity.as_ref().map(|k| conv(k.p));
                let Some(o) = self.out.parts.iter_mut().find(|p| p.fill.is_some() && cav.is_some_and(|k| p.pos.distance(k) < 1e-3)) else {
                    return self.err(line, "vent 之前要先有装了东西的容器（tube 或 pot，再 inside() fill()）");
                };
                let at = conv(c.p);
                let aim = v[1].as_ref().and_then(|v| v.vec3()).map(|a| conv(c.m * a)).unwrap_or(at - o.pos).normalize_or(Vec3::Y);
                o.fill.as_mut().unwrap().vents.push((at, aim, num(&v[0], 0.01).clamp(0.001, 0.3)));
                return Ok(());
            }
            "cube" => {
                let v = a!("size", "center");
                let s = v[0].as_ref().and_then(|v| v.vec3()).unwrap_or(Vec3::ONE);
                if s.min_element() <= 0.0 {
                    return self.err(line, "cube 的边长必须大于 0");
                }
                if !truth(&v[1]) {
                    c.p += c.m * (s / 2.0);
                }
                return self.emit(Prim::Box, vec3(s.x, s.z, s.y) / 2.0, 1.0, &c, line);
            }
            "sphere" => {
                let r = num(&a!("r")[0], 1.0);
                return self.emit(Prim::Sph, Vec3::splat(r), 1.0, &c, line);
            }
            "cylinder" => {
                let v = a!("h", "r", "r1", "r2", "center");
                let h = num(&v[0], 1.0);
                let r = num(&v[1], 1.0);
                let (r1, r2) = (num(&v[2], r), num(&v[3], r));
                if h <= 0.0 || r1.max(r2) <= 0.0 {
                    return self.err(line, "cylinder 的高和半径必须大于 0");
                }
                if !truth(&v[4]) {
                    c.p += c.m * vec3(0.0, 0.0, h / 2.0);
                }
                let (a, b) = if r1 >= r2 {
                    (r1, r2)
                } else {
                    c.m *= Mat3::from_rotation_x(std::f32::consts::PI);
                    (r2, r1)
                };
                return self.emit(Prim::Cyl, vec3(a, h / 2.0, a), b / a, &c, line);
            }
            // 绳子和布：碰到部件的地方自己系上，见 world/soft.rs
            "cord" | "drape" => {
                let cord = name == "cord";
                let v = if cord { a!("from", "to", "r", "len", "hold") } else { a!("u", "v", "step", "peg", "r") };
                let Some(mat) = c.mat else {
                    return self.err(line, format!("{name} 没有材料，例如写成 {}() {name}(...)", if cord { "rope" } else { "cloth" }));
                };
                let (Some(a), Some(b)) = (v[0].as_ref().and_then(|v| v.vec3()), v[1].as_ref().and_then(|v| v.vec3())) else {
                    return self.err(line, if cord { "cord 需要 from 和 to，都是 [x,y,z]" } else { "drape 需要 u 和 v 两条边，都是 [x,y,z]" });
                };
                let step = num(&v[2], 0.2);
                if cord && a.distance(b) < 0.02 || !cord && (a.length() < 0.05 || b.length() < 0.05 || step < 0.05) {
                    return self.err(line, format!("{name} 太短了"));
                }
                let whole = |k: Vec3| conv(c.m * k);
                let (at, u, v2) = if cord { (c.p + c.m * a, Vec3::ZERO, whole(b - a)) } else { (c.p, whole(a), whole(b)) };
                self.out.softs.push(SoftSpec {
                    at: conv(at),
                    u,
                    v: v2,
                    step: if cord { 0.0 } else { step },
                    r: if cord { num(&v[2], 0.015) } else { num(&v[4], 0.002) },
                    len: if cord { num(&v[3], 0.0) } else { 0.0 },
                    hold: cord && truth(&v[4]),
                    peg: !cord && truth(&v[3]),
                    mat,
                    color: c.color,
                    temp: c.temp,
                    wet: c.wet,
                });
                return Ok(());
            }
            // 由木板围成的筒，记录内腔供 inside() 使用
            "tube" | "pot" => {
                let v = a!("h", "r", "wall", "staves", "lid");
                let (h, r, w) = (num(&v[0], 1.0), num(&v[1], 0.4), num(&v[2], 0.03));
                let n = num(&v[3], 10.0).max(5.0) as usize;
                let lid = v[4].is_none() && name == "tube" || truth(&v[4]);
                let half = std::f32::consts::PI / n as f32;
                let (rm, len) = (r - w / 2.0, 2.0 * r * half.tan() * 1.01);
                for i in 0..n {
                    let q = Mat3::from_rotation_z(2.0 * half * i as f32);
                    let mut k = c.clone();
                    k.p = c.p + c.m * (q * vec3(rm, 0.0, h / 2.0));
                    k.m = c.m * q;
                    self.emit(Prim::Box, vec3(w, h, len) / 2.0, 1.0, &k, line)?;
                }
                for (z, on) in [(w / 2.0, true), (h - w / 2.0, lid)] {
                    if on {
                        let mut k = c.clone();
                        k.p = c.p + c.m * vec3(0.0, 0.0, z);
                        self.emit(Prim::Cyl, vec3(r - w * 0.9, w / 2.0, r - w * 0.9), 1.0, &k, line)?;
                    }
                }
                self.cavity = Some(Cavity {
                    m: c.m,
                    p: c.p + c.m * vec3(0.0, 0.0, h / 2.0),
                    r: r - w,
                    h: h - w * 2.0,
                    group: c.group,
                });
                return Ok(());
            }
            "ring" => {
                let v = a!("r", "w", "t", "n");
                let (r, w, t) = (num(&v[0], 0.5), num(&v[1], 0.05), num(&v[2], 0.012));
                let n = num(&v[3], 8.0).max(3.0) as usize;
                let half = std::f32::consts::PI / n as f32;
                for i in 0..n {
                    let q = Mat3::from_rotation_z(2.0 * half * i as f32);
                    let mut k = c.clone();
                    k.p = c.p + c.m * (q * vec3(r, 0.0, 0.0));
                    k.m = c.m * q;
                    self.emit(Prim::Box, vec3(t, w, 2.0 * r * half.tan() * 1.02) / 2.0, 1.0, &k, line)?;
                }
                return Ok(());
            }
            // 场景摆放
            "at" if self.place.is_some() => {
                let Some(Stmt::Call { name: asset, .. }) = child else {
                    return self.err(line, "at(...) 后面要跟一个资产");
                };
                let v = a!("p", "rot", "z");
                let p = v[0].as_ref().and_then(|v| v.vec3()).unwrap_or(Vec3::ZERO);
                let mut sub = Eval {
                    pg: self.pg,
                    file: self.file.clone(),
                    line,
                    out: Built::default(),
                    groups: 0,
                    cavity: None,
                    rng: Rng::new(self.rng.next()),
                    depth: 0,
                    place: None,
                };
                sub.stmt(child.unwrap(), env, &Ctx::new())?;
                let built = check(sub.out, &self.pg.lib);
                self.place.as_mut().unwrap().push(Placement {
                    asset: asset.clone(),
                    pos: [p.x, -p.y],
                    z: num(&v[2], 0.0),
                    yaw: num(&v[1], 0.0).to_radians(),
                    built,
                });
                return Ok(());
            }
            _ => {
                let Some(asset) = self.pg.assets.get(name).cloned() else {
                    return self.err(line, format!("没有资产或模块 `{name}`"));
                };
                let mut e2 = self.bind(&asset.params, args, env, line, name)?;
                self.depth += 1;
                if self.depth > 60 {
                    return self.err(line, format!("`{name}` 嵌套太深"));
                }
                let file = std::mem::replace(&mut self.file, asset.file.clone());
                self.stmt(&asset.body, &mut e2, cx)?;
                self.file = file;
                self.line = line;
                self.depth -= 1;
                return Ok(());
            }
        }
        self.child(child, env, &c, line, name)
    }
    fn child(&mut self, child: Option<&Stmt>, env: &mut Env, c: &Ctx, line: u32, name: &str) -> Res<()> {
        match child {
            Some(s) => self.stmt(s, env, c),
            None => self.err(line, format!("`{name}()` 后面要跟一个形体")),
        }
    }
    fn emit(&mut self, prim: Prim, size: Vec3, taper: f32, c: &Ctx, line: u32) -> Res<()> {
        let Some(mat) = c.mat else {
            return self.err(line, "形体没有材料，例如写成 wood() cube(...)");
        };
        // 引擎基底下的旋转与缩放：R' = C·M·C⁻¹
        let cm = Mat3::from_cols(conv(Vec3::X), conv(Vec3::Y), conv(Vec3::Z));
        let m = cm * c.m * cm.transpose();
        let s = vec3(m.x_axis.length(), m.y_axis.length(), m.z_axis.length());
        let x = m.x_axis / s.x;
        let y = (m.y_axis - x * x.dot(m.y_axis)).normalize();
        let z = x.cross(y);
        self.out.parts.push(PartSpec {
            prim,
            pos: conv(c.p),
            rot: Quat::from_mat3(&Mat3::from_cols(x, y, z)),
            size: size * s,
            taper,
            mat,
            color: c.color,
            anchor: c.anchor,
            temp: c.temp,
            wet: c.wet,
            group: c.group,
            weld: c.weld,
            fill: None,
            battery: c.battery,
            lamp: c.lamp,
            turns: c.turns,
            cut: None,
            line,
        });
        if self.out.parts.len() > 4000 {
            return self.err(line, "一个资产的部件太多（上限 4000）");
        }
        Ok(())
    }
    /// 从第一个里挖掉其余的。什么形状都行；断开了就是几块
    fn difference(&mut self, child: Option<&Stmt>, env: &mut Env, c: &Ctx, line: u32) -> Res<()> {
        let Some(Stmt::Block(v)) = child else {
            return self.err(line, "difference() 后面要跟 { }");
        };
        let mut env = env.clone();
        let mut it = v.iter();
        let base = self.out.parts.len();
        for s in it.by_ref() {
            self.stmt(s, &mut env, c)?;
            if !matches!(s, Stmt::On(_, s) if matches!(**s, Stmt::Assign(..))) {
                break;
            }
        }
        let cut = self.out.parts.len();
        for s in it {
            self.stmt(s, &mut env, c)?;
        }
        let cutters = self.out.parts.split_off(cut);
        let targets = self.out.parts.split_off(base);
        if let Some(t) = targets.iter().chain(&cutters).find(|t| t.fill.is_some()) {
            return self.err(t.line, "装着东西的不能放进 difference：先挖，再往里装");
        }
        let tools: Vec<_> = cutters.iter().map(|k| k.solid()).collect();
        for t in targets {
            let Some(left) = carve::carve(&t.solid(), &tools).or_else(|e| self.err(line, format!("这个洞挖不出来（{e}），把要挖的东西挪开一点点再试")))? else {
                self.out.parts.push(t);
                continue;
            };
            if left.is_empty() {
                self.out.warnings.push(format!("第 {line} 行：difference 把整个形体都挖没了"));
            }
            for (c, mid) in left {
                let mut n = t.clone();
                n.pos = t.pos + t.rot * mid;
                n.size = geom::half_extents(&Shape::Hull(c.hull.clone()), Vec3::ONE);
                n.cut = Some(c);
                self.out.parts.push(n);
            }
        }
        Ok(())
    }
}

/// 结构检查：同一组里悬空的部件给出警告
fn check(mut b: Built, lib: &Matter) -> Built {
    let n = b.parts.len();
    let boxes: Vec<_> = b.parts.iter().map(|p| aabb(p.pos, p.rot, p.size)).collect();
    let mut root: Vec<usize> = (0..n).collect();
    fn find(r: &mut [usize], mut i: usize) -> usize {
        while r[i] != i {
            r[i] = r[r[i]];
            i = r[i];
        }
        i
    }
    for i in 0..n {
        for j in 0..i {
            let (a, c) = (&boxes[i], &boxes[j]);
            let e = Vec3::splat(0.03);
            if b.parts[i].group == b.parts[j].group && (a.0 - e).cmple(c.1).all() && (c.0 - e).cmple(a.1).all() {
                let (x, y) = (find(&mut root, i), find(&mut root, j));
                root[x] = y;
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    for i in 0..n {
        let r = find(&mut root, i);
        let alone = (0..n).all(|j| j == i || find(&mut root, j) != r);
        // 用绳子吊着的不算悬空
        let hung = b.softs.iter().any(|s| [s.at, s.at + s.v].iter().any(|p| (boxes[i].0 - *p).max(*p - boxes[i].1).max_element() < 0.08) || s.hold);
        if alone && !hung && n > 1 && boxes[i].0.y > 0.05 && !b.parts[i].anchor && b.parts[i].group == 0 && seen.insert(r) {
            let p = &b.parts[i];
            b.warnings.push(format!("第 {} 行：{}部件悬空，没有接触其他部件", p.line, lib.get(p.mat).title));
        }
    }
    b
}

const KEYWORDS: &[&str] = &[
    "splinter", "shatter", "crumble", "ductile", "soft", "solid", "liquid", "gas", "powder", "wood_look",
    "stone_look", "metal", "glassy", "leafy", "cloth", "brick", "grain", "plain", "icy",
];

impl Program {
    pub fn compile(files: &[(String, String)], schema: &Schema) -> Result<Program, Vec<Error>> {
        Program::compile_after(files, schema, &Kept::default())
    }
    /// 正在玩的世界按次序认材料，所以 was 里有的照原来的次序排，新的接在后面，写在哪个文件都换得上。
    /// 这次删掉了的也留着原来的写法，世界里用它做的东西还在；重新进游戏就没有了
    pub fn compile_after(files: &[(String, String)], schema: &Schema, was: &Kept) -> Result<Program, Vec<Error>> {
        let mut pg = Program {
            seed: 42,
            defs: vec![],
            lands: vec![],
            lib: Matter::default(),
            mats_at: vec![],
            kept: Kept::default(),
            assets: HashMap::new(),
            order: vec![],
            funcs: HashMap::new(),
            scene: vec![],
            globals: Env::new(),
        };
        let (mut mats, mut rxs, mut errs) = (vec![], vec![], vec![]);
        let mut defs: Vec<(String, String, Block)> = vec![];
        for (file, src) in files {
            let r = (|| -> Res<()> {
                let mut p = Parser { t: lex(src, file)?, i: 0, file };
                while *p.peek() != Tok::Eof {
                    let kw = p.ident()?;
                    match kw.as_str() {
                        "material" => mats.push((file.clone(), p.fields()?)),
                        "reaction" => rxs.push((file.clone(), p.fields()?)),
                        "asset" | "module" | "function" => {
                            let name = p.ident()?;
                            let title = p.opt_title(&name);
                            let mut params = vec![];
                            p.want("(")?;
                            while !p.is(")") {
                                let n = p.ident()?;
                                let d = if p.eat("=") { Some(p.expr()?) } else { None };
                                params.push((n, d));
                                if !p.eat(",") {
                                    break;
                                }
                            }
                            p.want(")")?;
                            if kw == "function" {
                                p.want("=")?;
                                let e = p.expr()?;
                                p.want(";")?;
                                pg.funcs.insert(name, (params, e));
                            } else {
                                let body = p.block()?;
                                if kw == "asset" {
                                    pg.order.push(name.clone());
                                }
                                let a = Asset { name: name.clone(), title, params, body, file: file.clone() };
                                if pg.assets.insert(name.clone(), Arc::new(a)).is_some() {
                                    return p.err(format!("资产 `{name}` 重复定义"));
                                }
                            }
                        }
                        "scene" => {
                            let name = p.ident()?;
                            pg.scene.push((name, file.clone(), p.lines()?));
                        }
                        k if k == "land" || schema.kinds.iter().any(|d| d.0 == k) => defs.push((file.clone(), kw.clone(), p.fields()?)),
                        k => return p.err(format!("顶层不能写 `{k}`")),
                    }
                }
                Ok(())
            })();
            errs.extend(r.err());
        }
        // 有文件没读完，后面的检查会把没读到的都当成不存在，先不查
        if !errs.is_empty() {
            return Err(errs);
        }
        if !was.0.is_empty() {
            let gone: Vec<_> = was.0.iter().filter(|w| !mats.iter().any(|m: &(String, Block)| m.1.name == w.1.name)).cloned().collect();
            mats.extend(gone);
            let rank: HashMap<&str, usize> = was.0.iter().enumerate().map(|(k, m)| (m.1.name.as_str(), k)).collect();
            mats.sort_by_key(|m| rank.get(m.1.name.as_str()).copied().unwrap_or(usize::MAX));
        }
        pg.kept = Kept(Arc::new(mats.clone()));
        // 先粗读一遍：哪些料子搓得成绳、表里又没有现成的绳子，也要占个名字，见 cord.rs
        let mut rough = Matter::default();
        for (file, b) in &mats {
            let id = rough.add(&b.name, &b.title);
            for (k, e, _) in &b.fields {
                if let Ok(v) = pg.eval_const(e, file) {
                    let _ = rough.set(id, k, &v);
                }
            }
        }
        // 材料先全部登记名字，字段里才能互相引用（例如 melts = water）
        for (file, b) in &mats {
            pg.lib.add(&b.name, &b.title);
            pg.mats_at.push((file.clone(), b.line));
            // 写了成分的，化开、烤干以后的样子也占个名字，见 made.rs
            let id = pg.lib.find(&b.name).unwrap();
            let num = |k: &str| b.fields.iter().find(|f| f.0 == k).map(|f| pg.eval_const(&f.1, file).ok().and_then(|v| v.num()).map_or(0.0, |x| x as f32));
            let phase = b.fields.iter().find(|f| f.0 == "phase").and_then(|f| pg.eval_const(&f.1, file).ok()).map_or(0.0, |v| match v {
                Val::Str(s) => ["solid", "powder", "liquid", "gas"].iter().position(|x| *x == &*s).unwrap_or(0) as f32,
                _ => 0.0,
            });
            let keys = ["melt", "melts", "freeze", "freezes", "boil", "boils", "dissolves"];
            let nums: Vec<(&str, f32)> = crate::content::made::PARTS.into_iter().chain(keys).filter_map(|k| Some((k, num(k)?))).chain([("phase", phase)]).collect();
            let more = pg.lib.sprout(id, |k| nums.iter().find(|n| n.0 == k).map(|n| n.1));
            let more = more + rough.find(&b.name).map_or(0, |r| pg.lib.sprout_baths(r, &rough));
            pg.mats_at.extend(std::iter::repeat_n((file.clone(), b.line), more));
            if rough.find(&b.name).is_some_and(|r| rough.wants_cord(r)) {
                pg.lib.add_cord(id);
                pg.mats_at.push((file.clone(), b.line));
            }
        }
        pg.lib.air = match pg.lib.find("air") {
            Some(a) => a,
            None => pg.lib.add("air", "空气"),
        };
        for (file, b) in &mats {
            let mut vals = vec![];
            for (k, e, l) in &b.fields {
                match pg.eval_const(e, file) {
                    Ok(v) => vals.push((k.clone(), v, *l)),
                    Err(e) => errs.push(Error { line: *l, ..e }),
                }
            }
            let id = pg.lib.find(&b.name).unwrap();
            for (k, v, l) in vals {
                if let Err(m) = pg.lib.set(id, &k, &v) {
                    errs.push(Error { file: file.clone(), line: l, msg: m });
                }
            }
        }
        for (file, b) in &rxs {
            let mut vals = vec![];
            for (k, e, l) in &b.fields {
                match pg.eval_const(e, file) {
                    Ok(v) => vals.push((k.clone(), v)),
                    Err(e) => errs.push(Error { line: *l, ..e }),
                }
            }
            let bad = match &b.eq {
                None => Some("反应缺少反应式，例如 a*1 + b*1 -> c*2;".to_string()),
                Some((i, o)) => pg.lib.add_reaction(&b.name, &b.title, i, o, &vals).err(),
            };
            if let Some(msg) = bad {
                errs.push(Error { file: file.clone(), line: b.line, msg });
            }
        }
        // 推之前先填成分，推出反应；推完再填一遍，把推出来的比热、软化也带上
        pg.lib.raw = Some(Arc::new(pg.lib.clone()));
        pg.lib.braid();
        let bad = pg.lib.derive();
        pg.lib.braid();
        for (id, msg) in bad {
            let (file, line) = pg.mats_at[id.0 as usize].clone();
            errs.push(Error { file, line, msg });
        }
        for (file, kind, b) in &defs {
            let mut fields = HashMap::new();
            for (k, x, l) in &b.fields {
                let known = kind == "land" || schema.kinds.iter().any(|d| d.0 == kind && (d.1.contains(&k.as_str()) || d.1 == ["*"]));
                if !known {
                    errs.push(Error { file: file.clone(), line: *l, msg: format!("{kind} 没有字段 `{k}`") });
                }
                match pg.eval_const(x, file) {
                    Ok(v) => drop(fields.insert(k.clone(), v)),
                    Err(e) => errs.push(Error { line: *l, ..e }),
                }
            }
            if kind == "land" {
                let mut l = Land { name: b.name.clone(), bound: 98.0, pools: vec![Pool::default()], ..Default::default() };
                if let Some(Val::Str(v)) = fields.get("sea") {
                    match pg.lib.pool(v) {
                        Some(p) => l.pools[0] = p,
                        None => errs.push(Error { file: file.clone(), line: b.line, msg: format!("sea 要写一种液体，`{v}` 不是") }),
                    }
                }
                if let Some(v) = fields.get("bound").and_then(|v| v.num()) {
                    l.bound = v as f32;
                }
                if let Some(Val::List(v)) = fields.get("grow") {
                    for x in v.iter() {
                        let Val::List(x) = x else { continue };
                        let s = |i: usize| if let Some(Val::Str(s)) = x.get(i) { s.to_string() } else { String::new() };
                        let n = |i: usize, d: f32| x.get(i).and_then(|v| v.num()).map_or(d, |v| v as f32);
                        if !pg.assets.contains_key(&s(0)) {
                            errs.push(Error { file: file.clone(), line: b.line, msg: format!("grow 里的资产 `{}` 不存在", s(0)) });
                            continue;
                        }
                        l.grow.push(Grow {
                            asset: s(0),
                            zone: s(1),
                            dense: n(2, 0.5),
                            low: n(3, 1.2),
                            high: n(4, 999.0),
                            steep: n(5, 0.5),
                            clump: n(6, 0.0),
                        });
                    }
                }
                if let Some(Val::List(v)) = fields.get("brush") {
                    for x in v.iter() {
                        let Val::List(x) = x else { continue };
                        let Some(Val::Str(k)) = x.first() else { continue };
                        // 拿一种液体的名字当笔刷，就是装着它的一个湖
                        let (k, n) = match pg.lib.pool(k) {
                            Some(p) => ("lake", l.pour(p)),
                            None => (&**k, 0),
                        };
                        l.brushes.push((k.to_string(), x[1..].iter().filter_map(|v| v.num()).map(|v| v as f32).collect(), n));
                    }
                }
                // 同名的地形接着往下画
                match pg.lands.iter_mut().find(|x| x.name == l.name) {
                    Some(x) => {
                        x.bound = x.bound.max(l.bound);
                        if fields.contains_key("sea") {
                            x.pools[0] = l.pools[0].clone();
                        }
                        let to: Vec<u8> = l.pools.into_iter().enumerate().map(|(n, p)| if n == 0 { 0 } else { x.pour(p) }).collect();
                        x.brushes.extend(l.brushes.into_iter().map(|(k, a, n)| (k, a, to[n as usize])));
                        x.grow.extend(l.grow);
                    }
                    None => pg.lands.push(l),
                }
            } else {
                pg.defs.push(Def { kind: kind.clone(), name: b.name.clone(), title: b.title.clone(), file: file.clone(), line: b.line, fields, at: b.fields.iter().map(|f| (f.0.clone(), f.2)).collect() });
            }
        }
        // 引用的地点、人物、前置任务必须存在
        for (file, kind, b) in &defs {
            let Some(d) = pg.defs.iter().find(|d| d.kind == *kind && d.name == b.name) else { continue };
            for (k, want) in schema.links {
                let v = d.str(k);
                if !v.is_empty() && !pg.defs.iter().any(|x| x.kind == *want && x.name == v) {
                    errs.push(Error { file: file.clone(), line: b.line, msg: format!("`{}` 的 {k} 指向不存在的 `{v}`", b.name) });
                }
            }
        }
        // 每个资产用默认参数试建一次，尽早暴露错误
        if errs.is_empty() {
            for n in pg.order.clone() {
                errs.extend(pg.build(&n, 1).err());
            }
            for n in pg.scenes() {
                errs.extend(pg.scene(&n).err());
            }
        }
        if errs.is_empty() {
            Ok(pg)
        } else {
            Err(errs)
        }
    }
    fn evaluator(&self, file: &str, seed: u32) -> Eval<'_> {
        Eval {
            pg: self,
            file: file.into(),
            line: 0,
            out: Built::default(),
            groups: 0,
            cavity: None,
            rng: Rng::new(seed),
            depth: 0,
            place: None,
        }
    }
    fn eval_const(&self, e: &Expr, file: &str) -> Res<Val> {
        self.evaluator(file, 1).ev(e, &Env::new())
    }
    /// 用默认参数建造一个资产
    pub fn build(&self, name: &str, seed: u32) -> Res<Built> {
        let mut ev = self.evaluator("<spawn>", seed);
        ev.call(name, &[], None, 0, &mut Env::new(), &Ctx::new())?;
        Ok(check(ev.out, &self.lib))
    }
    pub fn scenes(&self) -> Vec<String> {
        self.scene.iter().map(|s| s.0.clone()).collect()
    }
    pub fn def(&self, kind: &str, name: &str) -> Option<&Def> {
        self.defs.iter().find(|d| d.kind == kind && d.name == name)
    }
    pub fn defs<'a>(&'a self, kind: &'a str) -> impl Iterator<Item = &'a Def> {
        self.defs.iter().filter(move |d| d.kind == kind)
    }
    pub fn scene(&self, name: &str) -> Res<Vec<Placement>> {
        Ok(self.scene_like(name, &Dice::new())?.0)
    }
    /// 没改过的句子沿用上次的随机数：在中间加一件、删一件，后面的不会跟着换样子。连同这次的随机数一起返回
    pub fn scene_like(&self, name: &str, old: &Dice) -> Res<(Vec<Placement>, Dice)> {
        let (mut all, mut dice) = (vec![], Dice::new());
        for (_, file, list) in self.scene.iter().filter(|s| s.0 == name) {
            let mut ev = self.evaluator(file, 7);
            ev.place = Some(vec![]);
            let mut env = Env::new();
            for (text, s) in list {
                let n = (0..).find(|n| !dice.contains_key(&(text.clone(), *n))).unwrap();
                let key = (text.clone(), n);
                if let Some(d) = old.get(&key) {
                    ev.rng = d.clone();
                }
                dice.insert(key, ev.rng.clone());
                ev.stmt(s, &mut env, &Ctx::new())?;
            }
            all.extend(ev.place.unwrap());
        }
        Ok((all, dice))
    }
}
