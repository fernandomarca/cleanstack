use laravel::config::queue::{Queue, RedisQueue};
use laravel::config::{self, Env};
use laravel::prelude::*;

#[config::section]
fn queue(env: &Env) -> Queue {
    let mut queue = Queue::from_env(env);

    queue.add_connection("redis", RedisQueue::from_env(env).block_for(5.seconds()));

    queue
}
