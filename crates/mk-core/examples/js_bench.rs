// Finds slow top-level module code in the OpenMouse bundle (developer aid).
// Build the marked bundle first: (cd crates/mk-core/js && MARK=1 node build.mjs)
fn main() {
    let src = std::fs::read_to_string("crates/mk-core/js/openmouse.marked.js").unwrap();
    let rt = rquickjs::Runtime::new().unwrap();
    rt.set_max_stack_size(4 << 20);
    let ctx = rquickjs::Context::full(&rt).unwrap();
    ctx.with(|ctx| {
        let last = std::cell::Cell::new(std::time::Instant::now());
        let mark = rquickjs::Function::new(ctx.clone(), move |path: String| {
            let dt = last.get().elapsed();
            if dt.as_millis() >= 40 {
                println!("{:>8} ms  {path}", dt.as_millis());
            }
            last.set(std::time::Instant::now());
        })
        .unwrap();
        ctx.globals().set("__mark", mark).unwrap();
        ctx.eval::<(), _>("globalThis.__native = { log(){} };").unwrap();
        let t = std::time::Instant::now();
        if let Err(e) = ctx.eval::<(), _>(src.as_str()) {
            println!("eval error {e}");
        }
        println!("total {:?}", t.elapsed());
    });
}
