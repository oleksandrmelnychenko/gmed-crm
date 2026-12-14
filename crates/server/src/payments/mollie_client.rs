use gmed_billing_core::mollie_client::MollieHttpClient;
use secrecy::{ExposeSecret, SecretString};

pub use gmed_billing_core::mollie_client::{
    CreatePayment, MOLLIE_DEFAULT_API_URL, MollieError, MolliePayment, is_payment_id, key_mode,
    mollie_amount,
};

pub struct MollieClient {
    http: MollieHttpClient,
    key: SecretString,
}

impl MollieClient {
    pub fn new(api_url: &str, key: SecretString) -> Result<Self, MollieError> {
        Ok(Self {
            http: MollieHttpClient::new(api_url)?,
            key,
        })
    }

    pub async fn create_payment(
        &self,
        request: &CreatePayment,
    ) -> Result<MolliePayment, MollieError> {
        self.http
            .create_payment(self.key.expose_secret(), request)
            .await
    }

    pub async fn get_payment(&self, id: &str) -> Result<MolliePayment, MollieError> {
        self.http.get_payment(self.key.expose_secret(), id).await
    }

    pub async fn capture_payment(&self, id: &str) -> Result<(), MollieError> {
        self.http
            .capture_payment(self.key.expose_secret(), id)
            .await
    }

    pub async fn list_methods(&self) -> Result<Vec<String>, MollieError> {
        self.http.list_methods(self.key.expose_secret()).await
    }
}
