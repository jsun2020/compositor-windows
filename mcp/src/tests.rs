use super::*;
#[test]
fn validate_matches_the_upstream_tool_shapes() {
    let all = tools();
    let schemas = all.as_array().unwrap();
    assert_eq!(schemas.len(), 30);
    let schema = |name: &str| &schemas.iter().find(|s| s["name"] == name).unwrap()["inputSchema"];
    assert!(validate(
        &json!({"width":8,"height":16}),
        schema("new_project")
    ));
    for value in [
        json!({"width":false,"height":1}),
        json!({"width":1}),
        json!({"width":1,"height":1,"extra":0}),
        json!({"width":30001,"height":12}),
    ] {
        assert!(!validate(&value, schema("new_project")));
    }
    let id = Uuid::new_v4().to_string();
    assert!(validate(
        &json!({"project_id":id,"milliseconds":null}),
        schema("set_gif_delay")
    ));
    assert!(!validate(
        &json!({"project_id":"unknown"}),
        schema("get_project")
    ));
}
#[test]
fn read_limits_and_atomic_message_delivery() {
    let path = std::env::temp_dir().join(format!("compositor-rpc-{}", Uuid::new_v4()));
    fs::create_dir(&path).unwrap();
    let file = path.join("active.json");
    publish(&file, &json!("hello")).unwrap();
    assert_eq!(read_json(&file, 15).unwrap(), "hello");
    assert!(read_json(&file, 1).is_err());
    publish(&file, &json!("second")).unwrap();
    assert_eq!(read_json(&file, 15).unwrap(), "second");
    fs::remove_dir_all(path).unwrap();
}
