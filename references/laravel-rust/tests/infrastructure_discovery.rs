use std::io::Write;
use std::sync::{Arc, Mutex};

use infrastructure::identity::UserModel;
use laravel::model::create;
use laravel::testing::prelude::*;

#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl Write for Captured {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The audit listeners live in the `infrastructure` crate, so they only run if the app discovers it.
#[laravel::test]
async fn listeners_from_the_infrastructure_crate_are_discovered(app: Application) {
    let admin = create!(UserModel::factory().admin() { email: "admin@example.test" })
        .await
        .unwrap();
    let logs = Captured::default();
    let writer = logs.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(move || writer.clone())
        .with_ansi(false)
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);

    app.post("/api/users")
        .acting_as(&admin)
        .json(json!({
            "name": "Jane Doe",
            "email": "jane@example.com",
            "password": "a-secure-password-123",
            "password_confirmation": "a-secure-password-123",
        }))
        .await
        .assert_created();

    let output = String::from_utf8(logs.0.lock().unwrap().clone()).unwrap();
    assert!(output.contains("user created"), "audit listener did not run:\n{output}");
}
