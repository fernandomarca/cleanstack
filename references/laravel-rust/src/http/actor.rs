use application::Actor;
use infrastructure::identity::UserModel;

/// The use cases' view of the signed-in user.
pub fn actor(user: &UserModel) -> Actor {
    Actor {
        id: user.id,
        is_admin: user.is_admin(),
    }
}
