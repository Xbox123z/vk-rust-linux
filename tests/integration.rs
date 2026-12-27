use vk_rust_linux::{api, auth, error::VkError, models};

#[test]
fn end_to_end_mock_flow() {
    // OAuth URL
    let u = auth::build_authorize_url(42, "http://127.0.0.1:8765/callback", "wall", "s1");
    assert!(u.contains("client_id=42"));
    // API 成功响应 -> 模型格式化
    let body = serde_json::json!({"response": {"count": 1, "items": [
        {"id": 5, "first_name": "Test", "last_name": "User", "online": 1}
    ]}});
    let resp = api::parse_api_body(body).unwrap();
    let lines: Vec<String> = models::extract_items(&resp).iter().map(models::format_user_item).collect();
    assert!(lines[0].contains("Test User"));
    // 风控错误停手
    let e = api::parse_api_body(serde_json::json!({"error": {"error_code": 17, "error_msg": "validation required"}})).unwrap_err();
    assert!(e.must_stop());
    assert!(matches!(e, VkError::Api { code: 17, .. }));
}
