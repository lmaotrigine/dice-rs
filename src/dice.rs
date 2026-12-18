use crate::{
    Advantage, Context, Crit, Error, Formatter, RandomSource, SimpleFormatter, ast,
    context::ExpressionContext,
    errors::ParseError,
    expr::{BinOp, Dice, Expression, Literal, Number, NumberKind, Parenthetical, Set, SetOp, UnOp},
};
use chumsky::Parser;

#[cfg(feature = "caching")]
static CACHE: std::sync::LazyLock<quick_cache::sync::Cache<String, ast::Expression>> =
    std::sync::LazyLock::new(|| quick_cache::sync::Cache::new(256));

/// The result of a roll, containing the evaluated expression and the original
/// AST.
#[derive(Clone)]
pub struct RollResult<F: Formatter = SimpleFormatter> {
    ast: ast::Expression,
    expr: Number,
    formatter: F,
}

impl<F: Formatter> RollResult<F> {
    pub(crate) const fn new(ast: ast::Expression, roll: Number, formatter: F) -> Self {
        Self { ast, formatter, expr: roll }
    }

    /// The comment attached to the expression, if any.
    #[must_use]
    pub fn comment(&self) -> Option<&str> {
        let NumberKind::Expression(e) = &self.expr.kind() else { unreachable!() };
        e.comment.as_deref()
    }

    /// The total value of the roll (truncated).
    #[expect(clippy::cast_possible_truncation)]
    #[must_use]
    pub fn total(&self) -> isize {
        self.expr.total() as isize
    }

    /// The actual total of the roll.
    #[must_use]
    pub fn total_f64(&self) -> f64 {
        self.expr.total()
    }

    /// Formats the roll result as a string.
    #[must_use]
    pub fn to_result(&self) -> String {
        self.formatter.format(&self.expr)
    }

    /// The parsed AST of this roll.
    #[must_use]
    pub const fn ast(&self) -> &ast::Expression {
        &self.ast
    }

    /// The crit result of this roll.
    #[must_use]
    pub fn crit(&self) -> Crit {
        let left = crate::utils::leftmost(&self.expr);
        let NumberKind::Dice(dice) = left.kind() else {
            return Crit::None;
        };
        let mut kept_set = left.kept_set();
        if !(kept_set.next().is_some() && kept_set.next().is_none() && dice.sides == 20) {
            return Crit::None;
        }
        match left.total() {
            1.0 => Crit::Failure,
            20.0 => Crit::Success,
            _ => Crit::None,
        }
    }

    /// Returns a reference to the evaluated expression of this roll.
    pub const fn expression(&self) -> &Number {
        &self.expr
    }

    /// Override the expression for this result.
    ///
    /// This does *not* sync with the AST.
    pub fn set_expression(&mut self, expr: Expression) {
        self.expr = Number::new(NumberKind::Expression(expr));
    }
}

impl<F: Formatter> core::fmt::Debug for RollResult<F> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("RollResult").field("total", &self.total()).finish()
    }
}

impl<F: Formatter> core::fmt::Display for RollResult<F> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        self.to_result().fmt(f)
    }
}

impl<'a> From<&'a RollResult> for f64 {
    fn from(value: &'a RollResult) -> Self {
        value.expr.total()
    }
}

impl<'a> From<&'a RollResult> for isize {
    fn from(value: &'a RollResult) -> Self {
        value.total()
    }
}

impl From<RollResult> for f64 {
    fn from(value: RollResult) -> Self {
        value.expr.total()
    }
}

impl From<RollResult> for isize {
    fn from(value: RollResult) -> Self {
        value.total()
    }
}

/// A builder for [`Roller`].
#[derive(Debug)]
pub struct RollerBuilder<C: Context = ExpressionContext, F: Formatter + Clone = SimpleFormatter> {
    context: C,
    allow_comments: bool,
    advantage: Advantage,
    formatter: F,
}

impl RollerBuilder {
    const fn new() -> Self {
        Self {
            context: ExpressionContext::new(1000),
            advantage: Advantage::None,
            allow_comments: false,
            formatter: SimpleFormatter,
        }
    }
}

impl<F: Formatter + Clone, C: Context> RollerBuilder<C, F> {
    /// Sets the context for this builder.
    pub fn context<T: Context>(self, context: T) -> RollerBuilder<T, F> {
        RollerBuilder {
            context,
            allow_comments: self.allow_comments,
            formatter: self.formatter,
            advantage: self.advantage,
        }
    }

    /// Whether to allow comments while parsing.
    ///
    /// This can be overridden for individual rolls using
    /// [`Roller::roll_with_options`].
    #[must_use]
    pub const fn allow_comments(mut self, allow_comments: bool) -> Self {
        self.allow_comments = allow_comments;
        self
    }

    /// Sets the advantage for this builder.
    ///
    /// This can be overridden for individual rolls using
    /// [`Roller::roll_with_options`].
    #[must_use]
    pub const fn advantage(mut self, advantage: Advantage) -> Self {
        self.advantage = advantage;
        self
    }

    /// Sets the formatter for this builder.
    ///
    /// The formatter will be cloned for every roll.
    pub fn formatter<T: Formatter + Clone>(self, formatter: T) -> RollerBuilder<C, T> {
        RollerBuilder {
            context: self.context,
            allow_comments: self.allow_comments,
            formatter,
            advantage: self.advantage,
        }
    }

    /// Builds the [`Roller`] with the current settings.
    pub fn build(self) -> Roller<C, F> {
        Roller {
            context: self.context,
            allow_comments: self.allow_comments,
            formatter: self.formatter,
            advantage: self.advantage,
        }
    }
}

/// Options for rolling a dice expression. Primarily, it is used to specify the
/// random number generator.
///
/// This can be used to override the settings of a [`Roller`] for a single roll.
#[derive(Debug, Clone, Copy, Default)]
pub struct RollerOptions<R> {
    allow_comments: Option<bool>,
    advantage: Option<Advantage>,
    rng: R,
}

#[cfg(any(feature = "rand", doc))]
impl RollerOptions<crate::rng::Rng> {
    /// Create a new [`RollerOptions`] with the default RNG.
    #[must_use]
    pub fn new() -> Self {
        Self { allow_comments: None, advantage: None, rng: crate::rng::rng() }
    }
}

#[cfg(any(not(feature = "rand"), doc))]
struct Unset;

#[cfg(any(not(feature = "rand"), doc))]
impl RollerOptions<Unset> {
    /// Create a new [`RollerOptions`]. You must specify a random number
    /// generator using [`RollerOptions::rng`] before rolling.
    #[must_use]
    pub const fn new() -> Self {
        Self { allow_comments: None, advantage: None, rng: Unset }
    }
}

impl<R> RollerOptions<R> {
    /// Specify the RNG to use for this roll.
    pub const fn rng<T: RandomSource>(rng: T) -> RollerOptions<T> {
        RollerOptions { allow_comments: None, advantage: None, rng }
    }

    /// Whether to allow comments while parsing.
    #[must_use]
    pub const fn allow_comments(mut self, allow_comments: bool) -> Self {
        self.allow_comments = Some(allow_comments);
        self
    }

    /// Advantage to roll with. Only applies to 1d20 rolls.
    #[must_use]
    pub const fn advantage(mut self, advantage: Advantage) -> Self {
        self.advantage = Some(advantage);
        self
    }
}

/// A roller for rolling dice expressions.
#[derive(Debug, Clone, Copy)]
pub struct Roller<C: Context = ExpressionContext, F: Formatter + Clone = SimpleFormatter> {
    context: C,
    allow_comments: bool,
    formatter: F,
    advantage: Advantage,
}

impl Roller<ExpressionContext, std::sync::Arc<crate::MarkdownFormatter>> {
    /// Creates a new [`Roller`] with a markdown formatter.
    #[inline]
    #[must_use]
    pub fn new_markdown() -> Self {
        Self {
            context: ExpressionContext::new(1000),
            allow_comments: false,
            formatter: std::sync::Arc::new(crate::MarkdownFormatter::new()),
            advantage: Advantage::None,
        }
    }
}

impl Roller {
    /// Creates a new [`Roller`] with a simple formatter.
    #[inline]
    #[must_use]
    pub const fn new() -> Self {
        Self {
            context: ExpressionContext::new(1000),
            allow_comments: false,
            formatter: SimpleFormatter,
            advantage: Advantage::None,
        }
    }

    /// Returns a new [`RollerBuilder`].
    #[must_use]
    pub const fn builder() -> RollerBuilder {
        RollerBuilder::new()
    }
}

impl<C: Context, F: Formatter + Clone> Roller<C, F> {
    fn eval<R: RandomSource>(&self, node: &ast::Node, rng: &mut R, counter: &mut C::Counter) -> Result<Number, Error> {
        match node {
            ast::Node::Expression(e) => self.eval_expr(e, rng, counter),
            ast::Node::Annotated(a) => self.eval_annotated(a, rng, counter),
            ast::Node::Dice(d) => self.eval_dice(d, rng, counter),
            ast::Node::Literal(l) => Ok(Self::eval_literal(*l)),
            ast::Node::Parenthetical(p) => self.eval_parenthetical(p, rng, counter),
            ast::Node::UnOp(u) => self.eval_un_op(u, rng, counter),
            ast::Node::BinOp(b) => self.eval_bin_op(b, rng, counter),
            ast::Node::Set(s) => self.eval_set(s, rng, counter),
            ast::Node::SetExpr(s) => self.eval_set_expr(s, rng, counter),
            ast::Node::DiceExpr(d) => Self::eval_dice_expr(d, rng, counter),
        }
    }

    fn eval_expr<R: RandomSource>(
        &self,
        node: &ast::Expression,
        rng: &mut R,
        counter: &mut C::Counter,
    ) -> Result<Number, Error> {
        Ok(Number::new(NumberKind::Expression(Expression::new(
            self.eval(&node.roll, rng, counter)?,
            node.comment.clone(),
        ))))
    }

    fn eval_annotated<R: RandomSource>(
        &self,
        node: &ast::Annotated,
        rng: &mut R,
        counter: &mut C::Counter,
    ) -> Result<Number, Error> {
        let mut target = self.eval(&node.value, rng, counter)?;
        target.annotation = Some(node.annotations.join(""));
        Ok(target)
    }

    fn eval_literal(node: ast::Literal) -> Number {
        Number::new(NumberKind::Literal(Literal::new(node.value())))
    }

    fn eval_parenthetical<R: RandomSource>(
        &self,
        node: &ast::Parenthetical,
        rng: &mut R,
        counter: &mut C::Counter,
    ) -> Result<Number, Error> {
        Ok(Number::new(NumberKind::Parenthetical(Parenthetical::new(self.eval(&node.value, rng, counter)?))))
    }

    fn eval_un_op<R: RandomSource>(
        &self,
        node: &ast::UnOp,
        rng: &mut R,
        counter: &mut C::Counter,
    ) -> Result<Number, Error> {
        Ok(Number::new(NumberKind::UnOp(UnOp::new(node.op, self.eval(&node.value, rng, counter)?))))
    }

    fn eval_bin_op<R: RandomSource>(
        &self,
        node: &ast::BinOp,
        rng: &mut R,
        counter: &mut C::Counter,
    ) -> Result<Number, Error> {
        Ok(Number::new(NumberKind::BinOp(BinOp::new(
            self.eval(&node.left, rng, counter)?,
            node.op,
            self.eval(&node.right, rng, counter)?,
        )?)))
    }

    fn eval_set<R: RandomSource>(
        &self,
        node: &ast::Set,
        rng: &mut R,
        counter: &mut C::Counter,
    ) -> Result<Number, Error> {
        let mut target = self.eval(&node.value, rng, counter)?;
        for op in &node.ops {
            let expr_op = SetOp::from(op);
            expr_op.operate(&mut target, counter, rng)?;
            if let NumberKind::Parenthetical(p) = target.kind_mut() {
                p.ops.push(expr_op);
            } else if let NumberKind::Set(s) = target.kind_mut() {
                s.ops.push(expr_op);
            }
        }
        Ok(target)
    }

    fn eval_set_expr<R: RandomSource>(
        &self,
        node: &ast::SetExpr,
        rng: &mut R,
        counter: &mut C::Counter,
    ) -> Result<Number, Error> {
        let values = node.values.iter().map(|v| self.eval(v, rng, counter)).collect::<Result<_, _>>()?;
        Ok(Number::new(NumberKind::Set(Set { values, ops: vec![] })))
    }

    fn eval_dice<R: RandomSource>(
        &self,
        node: &ast::Dice,
        rng: &mut R,
        counter: &mut C::Counter,
    ) -> Result<Number, Error> {
        let mut target = self.eval(&node.value, rng, counter)?;
        for op in &node.ops {
            let expr_op = SetOp::from(op);
            expr_op.operate(&mut target, counter, rng)?;
            if let NumberKind::Parenthetical(p) = target.kind_mut() {
                p.ops.push(expr_op);
            } else if let NumberKind::Set(s) = target.kind_mut() {
                s.ops.push(expr_op);
            } else if let NumberKind::Dice(d) = target.kind_mut() {
                d.ops.push(expr_op);
            }
        }
        Ok(target)
    }

    fn eval_dice_expr<R: RandomSource>(
        node: &ast::DiceExpr,
        rng: &mut R,
        counter: &mut C::Counter,
    ) -> Result<Number, Error> {
        Ok(Number::new(NumberKind::Dice(Dice::new(node.num, node.sides, counter, rng)?)))
    }

    #[inline]
    fn parse_comment(expr: &str) -> Result<ast::Expression, ParseError<'_>> {
        crate::parser::commented_expr().parse(expr).into_result()
    }

    #[inline]
    fn parse_no_comment(expr: &str) -> Result<ast::Expression, ParseError<'_>> {
        #[cfg(feature = "caching")]
        {
            CACHE.get_or_insert_with(expr, || crate::parser::expr().parse(expr).into_result())
        }
        #[cfg(not(feature = "caching"))]
        {
            crate::parser::expr().parse(expr).into_result()
        }
    }

    /// Parses a dice expression into an [`ast::Expression`].
    ///
    /// If the `caching` feature is enabled, and `allow_comments` is `false`,
    /// the result of parsing is stored in a global
    /// [cache][quick_cache::sync::Cache] of 256 elements.
    ///
    /// # Errors
    ///
    /// If the expression is invalid, an error is returned.
    #[inline]
    pub fn parse<'a>(&self, expr: &'a str, allow_comments: bool) -> Result<ast::Expression, ParseError<'a>> {
        if allow_comments { Self::parse_comment(expr) } else { Self::parse_no_comment(expr) }
    }

    #[inline]
    #[doc(hidden)]
    #[cfg(feature = "rand")]
    pub fn default_rng(&self) -> crate::rng::Rng {
        crate::rng::rng()
    }

    /// Rolls a parsed expression with the given advantage and RNG.
    ///
    /// # Errors
    ///
    /// If the expression is invalid, such as rolling a 0-sided die,
    /// [`Error::Value`] is returned. If the right hand side of a division
    /// (or modulo) is 0, [`Error::ZeroDivision`] is returned.
    #[inline]
    pub fn roll_expr<R: RandomSource>(
        &self,
        mut expr: ast::Expression,
        advantage: Advantage,
        rng: &mut R,
    ) -> Result<RollResult<F>, Error> {
        if advantage != Advantage::None {
            let ast::Node::Expression(e) = crate::utils::ast_with_adv(expr.into(), advantage) else { unreachable!() };
            expr = e;
        }
        let mut counter = self.context.new_counter();
        let dice_expr = self.eval_expr(&expr, rng, &mut counter)?;
        self.context.finish(counter);
        Ok(RollResult::new(expr, dice_expr, self.formatter.clone()))
    }

    /// Rolls a dice expression.
    ///
    /// # Errors
    ///
    /// If parsing fails, [`Error::Syntax`] is returned.
    ///
    /// If the expression is invalid, such as rolling a 0-sided die,
    /// [`Error::Value`] is returned. If the right hand side of a division
    /// (or modulo) is 0, [`Error::ZeroDivision`] is returned.
    #[inline]
    #[cfg(any(feature = "rand", doc))]
    #[cfg_attr(all(doc, not(doctest)), doc(cfg(feature = "rand")))]
    pub fn roll(&self, expr: &str) -> Result<RollResult<F>, Error> {
        let expr = self.parse(expr, self.allow_comments)?;
        self.roll_expr(expr, self.advantage, &mut crate::rng::rng())
    }

    /// Rolls a dice expression with options overriding those set in this
    /// [`Roller`].
    ///
    /// # Errors
    ///
    /// If parsing fails, [`Error::Syntax`] is returned.
    ///
    /// If the expression is invalid, such as rolling a 0-sided die,
    /// [`Error::Value`] is returned. If the right hand side of a division
    /// (or modulo) is 0, [`Error::ZeroDivision`] is returned.
    #[inline]
    pub fn roll_with_options<R: RandomSource>(
        &self,
        expr: &str,
        mut options: RollerOptions<R>,
    ) -> Result<RollResult<F>, Error> {
        let allow_comments = options.allow_comments.unwrap_or(self.allow_comments);
        let advantage = options.advantage.unwrap_or(self.advantage);
        let expr = self.parse(expr, allow_comments)?;
        self.roll_expr(expr, advantage, &mut options.rng)
    }
}

impl Default for Roller {
    fn default() -> Self {
        Self::new()
    }
}
