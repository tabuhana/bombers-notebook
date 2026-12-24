fn main() {
    println!("cargo:rerun-if-changed=bombers.ico");
    let mut program = winresource::WindowsResource::new();
    program.set_icon("bombers.ico");
    // What Windows calls it, in Task Manager and among what starts with Windows.
    program.set("ProductName", "Bombers");
    program.set("FileDescription", "Bombers");
    program.compile().expect("the icon goes into the program");
}
