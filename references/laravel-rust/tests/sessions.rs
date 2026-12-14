use infrastructure::identity::UserModel;
use laravel::model::create;
use laravel::testing::prelude::*;

#[laravel::test]
async fn the_login_page_renders(app: Application) {
    app.get("/login").await.assert_ok();
}

#[laravel::test]
async fn users_can_log_in(app: Application) -> laravel::Result<()> {
    let user = create!(UserModel::factory() { password: "test-password" }).await?;

    let response = app
        .post("/login")
        .form([("email", user.email.as_str()), ("password", "test-password")])
        .await;

    response.assert_redirect_to("/users").assert_authenticated_as(&user);

    app.get("/users").with_cookies_from(&response).await.assert_ok();

    Ok(())
}

#[laravel::test]
async fn a_wrong_password_is_rejected(app: Application) -> laravel::Result<()> {
    let user = create!(UserModel::factory() { password: "test-password" }).await?;

    app.post("/login")
        .from("/login")
        .form([("email", user.email.as_str()), ("password", "wrong")])
        .await
        .assert_redirect_back_with_errors(&["email"])
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn users_can_log_out(app: Application) -> laravel::Result<()> {
    let user = UserModel::factory().create().await?;

    app.post("/logout")
        .acting_as(&user)
        .await
        .assert_redirect_to("/login")
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn the_api_accepts_a_valid_token(app: Application) -> laravel::Result<()> {
    let hash = app::http::guards::ApiTokens::hash("token-de-teste");
    create!(UserModel::factory().admin() { api_token: hash }).await?;

    app.get("/api/users").token("token-de-teste").await.assert_ok();

    app.post("/api/users")
        .token("token-de-teste")
        .json(json!({
            "name": "Via Token",
            "email": "via-token@example.test",
            "password": "a-secure-password-123",
            "password_confirmation": "a-secure-password-123",
        }))
        .await
        .assert_created();

    Ok(())
}
