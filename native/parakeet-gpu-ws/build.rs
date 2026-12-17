fn main() {
    // transcribe-cpp links vulkan-1.lib but does not say where the SDK is.
    println!("cargo:rerun-if-env-changed=VULKAN_SDK");
    if let Ok(sdk) = std::env::var("VULKAN_SDK") {
        println!("cargo:rustc-link-search=native={sdk}/Lib");
    }
}
