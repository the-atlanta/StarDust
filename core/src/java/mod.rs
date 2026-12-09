//! Java: каталог вендоров, resolver (managed → system → download),
//! политика JVM-аргументов. Второй managed-вендор provisional до
//! прогона матрицы (docs/research/java-vendor-matrix.md).

pub mod args;
pub mod catalog;
pub mod resolver;

pub use catalog::{catalog, JavaCatalogEntry, JavaVendor, MANAGED_VENDORS};
pub use resolver::{JavaResolver, JavaRuntime, JavaSource};
