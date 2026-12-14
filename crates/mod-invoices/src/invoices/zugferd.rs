#[allow(unused_imports)]
pub(crate) use gmed_einvoice::zugferd::*;

#[cfg(test)]
mod tests {
    #[test]
    fn samples_can_be_exported_for_external_validation() {
        gmed_einvoice::zugferd::export_samples_for_external_validation();
    }
}
