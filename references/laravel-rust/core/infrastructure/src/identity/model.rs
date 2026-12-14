use laravel::auth::{Authenticatable, RememberToken};
use laravel::hash::PasswordHash;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use uuid::Uuid;

#[model(table = "users")]
#[derive(Authenticatable)]
pub struct UserModel {
    pub id: Uuid,
    pub name: String,
    pub email: String,
    pub email_verified_at: Option<Timestamp>,
    #[serde(skip)]
    pub password: PasswordHash,
    #[default]
    pub role: String,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    #[serde(skip)]
    pub api_token: Option<String>,
    /// Counts the stored changes; `LaravelUserRepository::save` refuses stale writes with it.
    #[default]
    pub version: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl UserModel {
    pub fn is_admin(&self) -> bool {
        self.role == "admin"
    }
}

#[factory(UserModel)]
pub struct UserFactory;

impl UserFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<UserModel> {
        create!(UserModel {
            name: fake.name(),
            email: fake.unique().email(),
            email_verified_at: laravel::now(),
            password: "password",
        })
    }

    pub fn admin(self) -> Self {
        self.state(|user, _| user.role("admin"))
    }

    pub fn unverified(self) -> Self {
        self.state(|user, _| user.email_verified_at(None::<Timestamp>))
    }
}
