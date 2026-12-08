pub mod checks;
pub mod number;

use mapache_editor::module::{Module, ModuleInfo};

pub struct Phone;

impl Module for Phone {
    fn info(&self) -> ModuleInfo {
        ModuleInfo { id: "phone", name: "Phone numbers", description: "Phone, mobile, fax and WhatsApp numbers checked for the country they are in, with fixes you choose to apply", opt_in: true, early: false }
    }

    fn earth_only(&self) -> bool {
        true
    }

    fn checks(&self) -> Vec<mapache_validator::Check> {
        vec![checks::check]
    }

    fn check_catalog(&self) -> Vec<(&'static str, &'static str)> {
        checks::CATALOG.to_vec()
    }

    fn off_by_default(&self) -> Vec<&'static str> {
        checks::OFF_BY_DEFAULT.to_vec()
    }
}

#[cfg(test)]
mod tests;
