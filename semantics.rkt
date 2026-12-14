#lang racket
(require redex)

;; Operational semantics of Parles.
;;
;; A program is (Env Expr Stack).  An expression is a row of words that is
;; evaluated from the right-hand end, as in the concrete syntax.
;;
;; Concrete syntax                      Here
;;   [a b -> body]                        (fn (a b) body ...)
;;   {a b -> body}  (a b -> body)         (block (a b) body ...)
;;   \x ...                               (pop x)
;;   \name [...]                          (pop (rec name)), run right after the fn
;;   \f [...]; \g [...]                    (pop (rec g f)) (fn g...) (fn f...)
;;   f : (A num -> A num)   as an argument  (word f)
;;   call, if, +, ...                     the same
;;
;; The static semantics is not modelled.  The one thing the type checker
;; decides that matters at run time is what a reference to a variable does,
;; and that is settled by how the variable is bound, never by what it holds:
;;
;;   x          a value.  A reference pushes it, even if it is a closure.
;;   (word x)   an argument declared with a function type.  A reference runs it.
;;   (rec x)    a name bound directly to a quote.  A reference runs it, and the
;;              name is in scope inside the quote itself, so it can recurse.
;;   (rec x y)  a group of such names, defined one straight after another and
;;              bound together, first name to the top of the stack.  Each is in
;;              scope inside all of the group's quotes, so they can call each
;;              other.
;;
;; A closure on the stack is run with the `call` operator.  A closure that is
;; about to be run is written (app Closure); a bare closure in an expression
;; is a value like any other and is pushed.

(define-language parles
  [Arg X (word X) (rec X X ...)]
  [Args (Arg ...)]
  [Group ((X Value) ...)]
  [Binding (X Value) (X word Value) (X rec Group)]
  [Env (env Binding ...)]
  [Stack (stack Value ...)]
  [Prog (Env Expr Stack)]
  [Bool #t #f]
  [Op call if + - * > < =]
  [Fn (fn Args Stmnt ...)]
  [Closure (cls Env Args Stmnt ...)]
  [Block (block Args Stmnt ...)]
  [App (app Closure)]
  [Proc App Block]
  [Word Op Fn Proc Value X]
  [Scope block fn expr]
  [Stmnt Word (pop Arg)]
  [Expr (expr Word ...)]
  [Idem number]
  [Value Closure Bool Idem]
  [C hole
     (Env hole Stack)
     (Env (expr Word ... C) Stack)]
  [(X Y) variable-not-otherwise-mentioned])

;TODO: Set up an explicit call stack so we're not nesting progs anymore

(define reduce
  (reduction-relation parles
   ;application rules
   (--> (Env (expr) (stack Value ...))
        (Value ...)
        "resolve")
   (--> (in-hole C (Scope Args ... Stmnt ... (pop Arg) Word ...))
        (in-hole C (Scope Args ... (block (Arg) Stmnt ...) Word ...))
        "scope")
   (--> (in-hole C (Scope (Arg_1 ...) (block (Arg_2 ...) Stmnt ...)))
        (in-hole C (Scope (Arg_1 ... Arg_2 ...) Stmnt ...))
        "merge")
   (--> (in-hole C (Env_1 (expr Word ... (Env_2 (expr) (stack Value_1 ...))) (stack Value_2 ...)))
        (in-hole C (Env_1 (expr Word ...) (stack Value_1 ... Value_2 ...)))
        "return")
   (--> (in-hole C (Env (expr Word ... Value_1) (stack Value_2 ...)))
        (in-hole C (Env (expr Word ...) (stack Value_1 Value_2 ...)))
        "push")
   (--> (in-hole C (Env (expr Word ... (fn Args Stmnt ...)) (stack Value ...)))
        (in-hole C (Env (expr Word ...) (stack (cls Env Args Stmnt ...) Value ...)))
        "closure")
   (--> (in-hole C (Env (expr Word_1 Word_2 ... Proc) Stack))
        (in-hole C (Env (expr Word_1 Word_2 ... (enter Env Stack Proc)) (stack)))
        "call")
   (--> (in-hole C (Env (expr Proc) Stack))
        (in-hole C (enter Env Stack Proc))
        "tail")
   ;variable references: what happens depends on how the variable was bound
   (--> (in-hole C (Env (expr Word ... X) (stack Value ...)))
        (in-hole C (Env (expr Word ...) (stack Value_x Value ...)))
        (where (val Value_x) (find X Env))
        "lookup-value")
   (--> (in-hole C (Env (expr Word ... X) Stack))
        (in-hole C (Env (expr Word ... (app Closure_x)) Stack))
        (where (word Closure_x) (find X Env))
        "lookup-word")
   (--> (in-hole C (Env (expr Word ... X) Stack))
        (in-hole C (Env (expr Word ... (app (unroll X Group))) Stack))
        (where (rec Group) (find X Env))
        "lookup-rec")
   (--> (in-hole C (Env (expr Word ... Op) Stack))
        (in-hole C (delta Op Env (expr Word ...) Stack))
        "op")))

(define-metafunction parles
  [(dispatch Env Args Stack Stmnt ...)
   ((make-env Env Args Stack)
    (expr Stmnt ...)
    (pop-stack Args Stack))])

;start running a block, in the current environment, or a closure, in its own
(define-metafunction parles
  [(enter Env Stack (block Args Stmnt ...))
   (dispatch Env Args Stack Stmnt ...)]
  [(enter Env_1 Stack (app (cls Env_2 Args Stmnt ...)))
   (dispatch Env_2 Args Stack Stmnt ...)])

;the innermost binding of a variable, tagged with its kind;
;a reference to an unbound variable is stuck
(define-metafunction parles
  [(find X (env (X Value) Binding ...)) (val Value)]
  [(find X (env (X word Value) Binding ...)) (word Value)]
  [(find X (env (X rec Group) Binding ...)) (rec Group)]
  [(find X (env Binding_1 Binding ...)) (find X (env Binding ...))]
  [(find X (env)) unbound])

;The closures of a group of recursive words were made before the words were
;bound, so their environments do not mention the words.  A binding of such a
;word holds the whole group, and each reference puts the group's bindings
;back into the closure it runs.
(define-metafunction parles
  [(unroll X Group)
   (cls (env Binding_g ... Binding ...) Args Stmnt ...)
   (where (cls (env Binding ...) Args Stmnt ...) (group-member X Group))
   (where (Binding_g ...) (group-bindings Group))])

(define-metafunction parles
  [(group-member X ((X Value) (Y Value_y) ...)) Value]
  [(group-member X ((Y_1 Value_1) (Y Value_y) ...)) (group-member X ((Y Value_y) ...))])

(define-metafunction parles
  [(group-bindings Group)
   ((X rec Group) ...)
   (where ((X Value) ...) Group)])

;bind arguments to the values on top of the stack, first argument to the top
(define-metafunction parles
  [(make-env Env () Stack) Env]
  [(make-env (env Binding ...) (X Arg ...) (stack Value_1 Value ...))
   (make-env (env (X Value_1) Binding ...) (Arg ...) (stack Value ...))]
  [(make-env (env Binding ...) ((word X) Arg ...) (stack Value_1 Value ...))
   (make-env (env (X word Value_1) Binding ...) (Arg ...) (stack Value ...))]
  [(make-env (env Binding ...) ((rec X ..._n) Arg ...) (stack Value_1 ..._n Value ...))
   (make-env (env Binding_g ... Binding ...) (Arg ...) (stack Value ...))
   (where (Binding_g ...) (group-bindings ((X Value_1) ...)))])

(define-metafunction parles
  [(pop-stack () Stack) Stack]
  [(pop-stack ((rec X ..._n) Arg ...) (stack Value_1 ..._n Value ...))
   (pop-stack (Arg ...) (stack Value ...))]
  [(pop-stack (Arg_1 Arg ...) (stack Value_1 Value ...))
   (pop-stack (Arg ...) (stack Value ...))])

(define-metafunction parles
  [(delta call Env (expr Word ...) (stack Closure Value ...))
   (Env (expr Word ... (app Closure)) (stack Value ...))]
  [(delta if Env (expr Word ...) (stack #t Closure_1 Closure_2 Value ...))
   (Env (expr Word ... (app Closure_1)) (stack Value ...))]
  [(delta if Env (expr Word ...) (stack #f Closure_1 Closure_2 Value ...))
   (Env (expr Word ... (app Closure_2)) (stack Value ...))]
  [(delta + Env Expr (stack number_1 number_2 Value ...))
   (Env Expr (stack ,(+ (term number_1) (term number_2)) Value ...))]
  [(delta - Env Expr (stack number_1 number_2 Value ...))
   (Env Expr (stack ,(- (term number_1) (term number_2)) Value ...))]
  [(delta * Env Expr (stack number_1 number_2 Value ...))
   (Env Expr (stack ,(* (term number_1) (term number_2)) Value ...))]
  [(delta < Env Expr (stack number_1 number_2 Value ...))
   (Env Expr (stack ,(< (term number_1) (term number_2)) Value ...))]
  [(delta > Env Expr (stack number_1 number_2 Value ...))
   (Env Expr (stack ,(> (term number_1) (term number_2)) Value ...))]
  [(delta = Env Expr (stack Value_1 Value_2 Value_3 ...))
   (Env Expr (stack ,(equal? (term Value_1) (term Value_2)) Value_3 ...))])

;; ---------------------------------------------------------------- tests

(test-predicate list? (redex-match parles
                                   (block Args Stmnt ... (pop Arg) Word ...)
                                   (term (block (b) + * a a (pop a) + 1 2 * b b))))

(test-predicate list? (redex-match parles
                                   (Env_1 (expr Word_1 ... (cls Env_2 Args Word_2 ...)) Stack)
                                   (term ((env) (expr (cls (env) (a) + 1 2)) (stack 3)))))

(test-predicate list? (redex-match parles
                                   (Scope Args ... Stmnt ... (pop Arg) Word ...)
                                   (term (expr * a a (pop a) + 1 2))))

;arithmetic, arguments in call order:  - 6 3
(test-->> reduce (term ((env) (expr - 6 3) (stack))) (term (3)))

;variables:  * a a \a + 1 2
(test-->> reduce (term ((env) (expr * a a (pop a) + 1 2) (stack))) (term (9)))
(test-->> reduce
          (term ((env) (expr + * a a (pop a) + 1 2 * b b (pop b) + 4 5) (stack)))
          (term (90)))

;an inner binding shadows an outer one:  {a -> {a -> a} 2} 1
(test-->> reduce (term ((env) (expr (block (a) (block (a) a) 2) 1) (stack))) (term (2)))

;a value variable is pushed even when it holds a closure; `call` runs it
(test-->> reduce
          (term ((env) (expr (block (f) f) (fn () + 1) 5) (stack)))
          (term ((cls (env) () + 1) 5)))
(test-->> reduce
          (term ((env) (expr (block (f) call f call f) (fn () + 1) 5) (stack)))
          (term (7)))

;a word argument runs when referenced:  {f : (A num -> A num) -> f f} [+ 1] 5
(test-->> reduce
          (term ((env) (expr (block ((word f)) f f) (fn () + 1) 5) (stack)))
          (term (7)))

;if takes a boolean and two quotes and runs one of them
(test-->> reduce
          (term ((env) (expr (block (a) if < 5 6 (fn () + a 1) (fn () + a 2)) 10) (stack)))
          (term (11)))
(test-->> reduce
          (term ((env) (expr (block (a) if > 5 6 (fn () + a 1) (fn () + a 2)) 10) (stack)))
          (term (12)))

;a closure keeps the environment it was made in:
;  \adder [n -> [+ n]]; call adder 3 4
(test-->> reduce
          (term ((env) (expr call adder 3 4 (pop (rec adder)) (fn (n) (fn () + n))) (stack)))
          (term (7)))

;a word bound to a quote may use itself:
;  \fact [n -> if = n 0 [1] [* n fact - n 1]]; fact 5
(test-->> reduce
          (term ((env)
                 (expr fact 5
                       (pop (rec fact))
                       (fn (n) if = n 0 (fn () 1) (fn () * n fact - n 1)))
                 (stack)))
          (term (120)))

;  \fib [n -> if < n 2 [n] [+ fib - n 1 fib - n 2]]; fib 10
(test-->> reduce
          (term ((env)
                 (expr fib 10
                       (pop (rec fib))
                       (fn (n) if < n 2 (fn () n) (fn () + fib - n 1 fib - n 2)))
                 (stack)))
          (term (55)))

;a recursive word is still an ordinary word to the code after it,
;and can be passed on by quoting it:  \twice [f -> call f call f]; twice [inc] 5
(test-->> reduce
          (term ((env)
                 (expr twice (fn () inc) 5
                       (pop (rec twice)) (fn (f) call f call f)
                       (pop (rec inc)) (fn () + 1))
                 (stack)))
          (term (7)))

;words defined one straight after another may use each other:
;  \even [n -> if = n 0 [1] [odd - n 1]];
;  \odd [n -> if = n 0 [0] [even - n 1]]; even 10 odd 7 even 7
(test-->> reduce
          (term ((env)
                 (expr even 10 odd 7 even 7
                       (pop (rec odd even))
                       (fn (n) if = n 0 (fn () 0) (fn () even - n 1))
                       (fn (n) if = n 0 (fn () 1) (fn () odd - n 1)))
                 (stack)))
          (term (1 1 0)))

;a group is bound in one step, so a word may be used by a quote written before it:
;  \f [g 1]; \g [x -> + x 1]; f
(test-->> reduce
          (term ((env) (expr f (pop (rec g f)) (fn (x) + x 1) (fn () g 1)) (stack)))
          (term (2)))

(test-results)

;; ---------------------------------------------------------------- traces

#;(traces reduce
          (term ((env) (expr + 1 2) (stack))))

#;(traces reduce
          (term ((env) (expr call (fn () + 1 2)) (stack))))

#;(traces reduce
          (term ((env) (expr call (fn (a) + 1 2) 3) (stack))))

#;(traces reduce
          (term ((env) (expr call (fn (a b) b a) 2 1) (stack))))

#;(traces reduce
          (term ((env) (expr (block ((word a)) a) (fn (a b) + a b) 2 1) (stack))))

#;(traces reduce
          (term ((env) (expr * a a (pop a) + 1 2) (stack))))

#;(traces reduce
          (term ((env) (expr + * a a * b b (pop a) (pop b) + 1 2 + 4 5) (stack))))

#;(traces reduce
          (term ((env)
                 (expr (block (a) if < 5 6 (fn () + a 1) (fn () + a 2)) 10)
                 (stack))))

(traces reduce
        (term ((env)
               (expr fact 2
                     (pop (rec fact))
                     (fn (n) if = n 0 (fn () 1) (fn () * n fact - n 1)))
               (stack))))
