use laravel::event::Event;
use uuid::Uuid;

#[derive(Event)]
#[event(broadcast(private = "users"))]
pub struct UserCreated {
    pub user_id: Uuid,
    pub created_by: Uuid,
}

#[derive(Event)]
#[event(broadcast(private = "users"))]
pub struct UserRemoved {
    pub user_id: Uuid,
    pub removed_by: Uuid,
}

#[derive(Event)]
#[event(broadcast(private = "users"))]
pub struct UserUpdated {
    pub user_id: Uuid,
    pub updated_by: Uuid,
}
