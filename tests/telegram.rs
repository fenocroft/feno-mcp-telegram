use feno_mcp_telegram::{Telegram, callback, esc};
use serde_json::{Value, json};
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{body_partial_json, method, path},
};

fn msg(id: i64) -> Value {
    json!({"message_id":id,"date":1730000000,"chat":{"id":42,"type":"private"},"text":"ok"})
}
fn reply(id: i64) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({"ok":true,"result":msg(id)}))
}
async fn mock(server: &MockServer, endpoint: &str, body: Value, response: ResponseTemplate) {
    Mock::given(method("POST"))
        .and(path(format!(
            "/bot123:fake/{}{}",
            endpoint[..1].to_uppercase(),
            &endpoint[1..]
        )))
        .and(body_partial_json(body))
        .respond_with(response)
        .expect(1)
        .mount(server)
        .await;
}
fn status() -> Value {
    json!({"channel_id":"42","thread_id":null,"status_msg_id":null,"run_id":"01ARZ3NDEKTSV4RRFFQ69G5FAV","short_code":"ABCD","agent_id":"<agent>","goal":"<x & y>","state":"working","step_current":2,"step_budget":9,"active_tool":"x&y","cache_hit_pct":20,"show_cancel_button":true})
}
#[test]
fn inbound_fixtures_and_encoding() {
    let bot = Telegram::new("123:fake", Some("-1001,42")).unwrap();
    assert_eq!(esc("<&>"), "&lt;&amp;&gt;");
    let id = "01ARZ3NDEKTSV4RRFFQ69G5FAV";
    let data = callback("a", id).unwrap();
    assert_eq!(data.len(), 25);
    for (kind, action) in [
        ("a", "approval_decision"),
        ("d", "approval_decision"),
        ("c", "cancel_run"),
    ] {
        let ev=bot.normalize(&json!({"callback_query":{"from":{"id":123,"is_bot":false},"data":callback(kind,id).unwrap(),"message":{"message_id":77,"chat":{"id":-1001},"message_thread_id":55}}})).unwrap();
        assert_eq!(ev["actor_id"], "123");
        assert_eq!(ev["thread_id"], "topic:55");
        assert_eq!(ev["action"]["kind"], action);
        assert_eq!(
            ev["action"][if kind == "c" { "run_id" } else { "approval_id" }],
            id
        );
    }
    let ev=bot.normalize(&json!({"message":{"message_id":10,"from":{"id":999},"chat":{"id":42,"type":"private"},"text":"deny: no","reply_to_message":{"message_id":9}}})).unwrap();
    assert_eq!(ev["reply_to_msg_id"], "9");
    assert_eq!(ev["thread_id"], "9");
    assert_eq!(ev["action"]["text"], "deny: no");
    let ev=bot.normalize(&json!({"message":{"message_id":10,"from":{"id":999},"chat":{"id":-1001,"type":"supergroup"},"message_thread_id":55,"text":"hi"}})).unwrap();
    assert_eq!(ev["thread_id"], "topic:55");
    let ev=bot.normalize(&json!({"message":{"message_id":10,"from":{"id":999},"chat":{"id":42,"type":"private"},"text":"/feno hello"}})).unwrap();
    assert_eq!(ev["action"]["prompt"], "hello");
    assert!(bot.normalize(&json!({"message":{"message_id":10,"from":{"id":999},"chat":{"id":43},"text":"/feno go"}})).is_none());
    assert!(bot.normalize(&json!({"message":{"message_id":10,"from":{"id":999,"is_bot":true},"chat":{"id":42},"text":"/feno go"}})).is_none());
    assert!(callback("c", &"x".repeat(63)).is_err());
}
#[tokio::test]
async fn all_outbound_methods_and_reply_modes() {
    let server = MockServer::start().await;
    let bot = Telegram::new("123:fake", None)
        .unwrap()
        .with_base(&server.uri());
    let mut expected = status();
    expected["thread_id"] = json!("topic:7");
    mock(&server,"sendMessage",json!({"chat_id":42,"message_thread_id":7,"parse_mode":"HTML","text":"<b>[#ABCD] &lt;agent&gt;</b>\n&lt;x &amp; y&gt;\nState: working\nStep: 2/9\nTool: x&amp;y\nCache: 20%","reply_markup":{"inline_keyboard":[[{"text":"Cancel Run","callback_data":callback("c","01ARZ3NDEKTSV4RRFFQ69G5FAV").unwrap()}]]}}),reply(9)).await;
    let result = bot.call("feno_chat.upsert_status", expected).await.unwrap();
    assert_eq!(result, json!({"thread_id":"topic:7","status_msg_id":"9"}));
    mock(&server,"editMessageText",json!({"chat_id":42,"message_id":9,"parse_mode":"HTML","text":"<b>[#ABCD] &lt;agent&gt;</b>\n&lt;x &amp; y&gt;\nState: working\nStep: 2/9\nTool: x&amp;y\nCache: 20%","reply_markup":{"inline_keyboard":[]}}),reply(9)).await;
    let mut edited = status();
    edited["thread_id"] = json!("9");
    edited["status_msg_id"] = json!("9");
    edited["show_cancel_button"] = json!(false);
    assert_eq!(
        bot.call("feno_chat.upsert_status", edited).await.unwrap()["status_msg_id"],
        "9"
    );
    mock(&server,"sendMessage",json!({"chat_id":42,"reply_parameters":{"message_id":9},"parse_mode":"HTML","text":"<b>[#ABCD] Approval: &lt;run&gt;</b>\na&amp;b\n<pre>x&lt;y</pre>\n<pre>&lt;diff&gt;</pre>\nReply directly to this card with deny: &lt;reason&gt; to attach feedback","reply_markup":{"inline_keyboard":[[{"text":"✅ Approve","callback_data":"a:abc"},{"text":"❌ Deny","callback_data":"d:abc"}]]}}),reply(10)).await;
    let approval = json!({"channel_id":"42","thread_id":"9","approval_id":"abc","short_code":"ABCD","tool_name":"<run>","risk_summary":"a&b","tool_args_preview":"x<y","diff_preview":"<diff>"});
    assert_eq!(
        bot.call("feno_chat.prompt_approval", approval)
            .await
            .unwrap()["message_id"],
        "10"
    );
    mock(&server,"editMessageText",json!({"chat_id":42,"message_id":9,"text":"<b>[#ABCD] bot: done</b>\n&lt;ok&gt;&amp;","reply_markup":{"inline_keyboard":[]}}),reply(9)).await;
    let finish = json!({"channel_id":"42","thread_id":"9","status_msg_id":"9","short_code":"ABCD","agent_id":"bot","state":"done","summary_markdown":"<ok>&"});
    assert_eq!(
        bot.call("feno_chat.finish_run", finish).await.unwrap()["message_id"],
        "9"
    );
    mock(&server,"sendMessage",json!({"chat_id":42,"reply_parameters":{"message_id":9},"text":"<b>[#ABCD] bot: done</b>\nok"}),reply(11)).await;
    assert_eq!(bot.call("feno_chat.finish_run",json!({"channel_id":"42","thread_id":"9","short_code":"ABCD","agent_id":"bot","state":"done","summary_markdown":"ok"})).await.unwrap()["message_id"],"11");
    for (reaction, emoji) in [
        ("eyes", "👀"),
        ("white_check_mark", "✅"),
        ("no_entry", "🚫"),
    ] {
        mock(
            &server,
            "setMessageReaction",
            json!({"chat_id":42,"message_id":9,"reaction":[{"type":"emoji","emoji":emoji}]}),
            ResponseTemplate::new(200).set_body_json(json!({"ok":true,"result":true})),
        )
        .await;
        assert_eq!(
            bot.call(
                "feno_chat.ack_input",
                json!({"channel_id":"42","message_id":"9","reaction":reaction})
            )
            .await
            .unwrap()["ok"],
            true
        );
    }
    assert!(
        bot.call(
            "feno_chat.ack_input",
            json!({"channel_id":"42","message_id":"9","reaction":"bad"})
        )
        .await
        .is_err()
    );
}
#[tokio::test]
async fn updates_and_ack_callback_over_teloxide() {
    let server = MockServer::start().await;
    let bot = Telegram::new("123:fake", None)
        .unwrap()
        .with_base(&server.uri());
    let update = json!({"update_id":99,"message":{"message_id":10,"date":1730000000,"from":{"id":123,"is_bot":false,"first_name":"User"},"chat":{"id":42,"type":"private","first_name":"User"},"text":"/feno go"}});
    mock(&server,"getUpdates",json!({"offset":0,"timeout":30,"allowed_updates":["message","callback_query"]}),ResponseTemplate::new(200).set_body_json(json!({"ok":true,"result":[update,
        {"update_id":100,"message":{"message_id":12,"date":1730000000,"from":{"id":456,"is_bot":false,"first_name":"User"},"chat":{"id":42,"type":"private","first_name":"User"},"text":"deny: fix & retry","reply_to_message":{"message_id":9,"date":1730000000,"chat":{"id":42,"type":"private","first_name":"User"},"text":"approval"}}},
        {"update_id":101,"callback_query":{"id":"q1","from":{"id":456,"is_bot":false,"first_name":"User"},"chat_instance":"1","data":"a:abc","message":{"message_id":9,"date":1730000000,"chat":{"id":42,"type":"private","first_name":"User"},"text":"approval"}}}
    ]}))).await;
    let updates = bot.api("getUpdates", json!({"offset":0})).await.unwrap();
    let event = bot.normalize(&updates[0]).unwrap();
    assert_eq!(event["actor_id"], "123");
    assert_eq!(event["action"]["prompt"], "go");
    let reply = bot.normalize(&updates[1]).unwrap();
    assert_eq!(reply["reply_to_msg_id"], "9");
    assert_eq!(reply["action"]["text"], "deny: fix & retry");
    let click = bot.normalize(&updates[2]).unwrap();
    assert_eq!(click["actor_id"], "456");
    assert_eq!(click["action"]["approval_id"], "abc");
    mock(
        &server,
        "answerCallbackQuery",
        json!({"callback_query_id":"q1"}),
        ResponseTemplate::new(200).set_body_json(json!({"ok":true,"result":true})),
    )
    .await;
    bot.api("answerCallbackQuery", json!({"callback_query_id":"q1"}))
        .await
        .unwrap();
}

#[tokio::test]
async fn sdk_duplex_calls_and_inbound_notification() {
    use feno_mcp_telegram::adapter::Adapter;
    use feno_plugin_sdk::testing::spawn_chat;
    let server = MockServer::start().await;
    let bot = Telegram::new("123:fake", None)
        .unwrap()
        .with_base(&server.uri());
    let update = json!({"update_id":99,"message":{"message_id":88,"date":1730000000,"from":{"id":123,"is_bot":false,"first_name":"User"},"chat":{"id":42,"type":"private","first_name":"User"},"text":"deny: fix","reply_to_message":{"message_id":10,"date":1730000000,"chat":{"id":42,"type":"private","first_name":"User"},"text":"approval"}}});
    mock(
        &server,
        "getUpdates",
        json!({"offset":0}),
        ResponseTemplate::new(200).set_body_json(json!({"ok":true,"result":[update]})),
    )
    .await;
    Mock::given(method("POST"))
        .and(path("/bot123:fake/GetUpdates"))
        .and(body_partial_json(json!({"offset":100})))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(std::time::Duration::from_secs(10))
                .set_body_json(json!({"ok":true,"result":[]})),
        )
        .mount(&server)
        .await;
    mock(
        &server,
        "sendMessage",
        json!({"chat_id":42,"message_thread_id":7}),
        reply(9),
    )
    .await;
    mock(
        &server,
        "sendMessage",
        json!({"chat_id":42,"reply_parameters":{"message_id":9}}),
        reply(10),
    )
    .await;
    mock(
        &server,
        "editMessageText",
        json!({"chat_id":42,"message_id":9,"text":"<b>[#ABCD] bot: done</b>\nfinished"}),
        reply(9),
    )
    .await;
    mock(
        &server,
        "setMessageReaction",
        json!({"chat_id":42,"message_id":88,"reaction":[{"type":"emoji","emoji":"👀"}]}),
        ResponseTemplate::new(200).set_body_json(json!({"ok":true,"result":true})),
    )
    .await;
    let mut h = spawn_chat(Adapter(bot));
    h.initialize().await.unwrap();
    let mut initial = status();
    initial["thread_id"] = json!("topic:7");
    initial["mode"] = json!("readonly");
    let approval = json!({"channel_id":"42","thread_id":"9","run_id":"run","short_code":"ABCD","approval_id":"abc","agent_id":"bot","tool_name":"tool","tool_args_preview":"{}","risk_summary":"risk","diff_preview":null,"mention_actor_ids":[]});
    let finish = json!({"channel_id":"42","thread_id":"9","status_msg_id":"9","run_id":"run","short_code":"ABCD","agent_id":"bot","state":"done","summary_markdown":"finished"});
    let ack = json!({"channel_id":"42","message_id":"88","reaction":"eyes"});
    for (id, name, args) in [
        (1, "feno_chat.upsert_status", initial),
        (2, "feno_chat.prompt_approval", approval),
        (3, "feno_chat.finish_run", finish),
        (4, "feno_chat.ack_input", ack),
    ] {
        h.send(&json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":name,"arguments":args}})).await.unwrap();
    }
    let mut ids = Vec::new();
    let mut got_event = false;
    for _ in 0..5 {
        let frame = tokio::time::timeout(std::time::Duration::from_secs(5), h.recv())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        if frame["method"] == "notifications/feno.chat.inbound" {
            got_event = true;
            assert_eq!(frame["params"]["actor_id"], "123");
            assert_eq!(frame["params"]["reply_to_msg_id"], "10");
        } else {
            assert!(frame.get("error").is_none(), "{frame}");
            assert_ne!(frame["result"]["isError"], true, "{frame}");
            ids.push(frame["id"].as_i64().unwrap());
        }
    }
    ids.sort();
    assert_eq!(ids, vec![1, 2, 3, 4]);
    assert!(got_event);
    h.shutdown().await.unwrap();
}
