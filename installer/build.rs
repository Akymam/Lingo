fn main() {
    slint_build::compile_with_config("ui/setup.slint", slint_build::CompilerConfiguration::new().with_style("fluent-dark".into())).unwrap();
    println!("cargo:rerun-if-changed=parts.txt"); println!("cargo:rerun-if-changed=ui/lingo.ico");
    let mut r = winresource::WindowsResource::new(); r.set_icon("ui/lingo.ico").set("ProductName", "Lingo").set("FileDescription", "Установка Lingo");
    // "asInvoker": without it Windows asks for administrator rights because of the word "Setup" in the name
    r.set_manifest(r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0"><trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security></trustInfo><compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application><supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/></application></compatibility><application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings><dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness><longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware></windowsSettings></application></assembly>"#);
    r.compile().unwrap();
}
