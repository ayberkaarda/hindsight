//! Prints the internal instructions of a module.

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("usage: list MODULE")?;
    let module = hs_vm::Module::new(&std::fs::read(path)?)?;
    for (name, export) in module.exports() {
        println!("export {name:?} {export:?}");
    }
    print!("{}", module.listing());
    Ok(())
}
