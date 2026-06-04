use rpc::signature::fetch_function_signature;

#[tokio::test]
#[ignore]
async fn fetch_known_selector_returns_transfer_signature() {
    let client = reqwest::Client::new();
    // 0xa9059cbb is the ERC-20 transfer(address,uint256) selector
    let selector = [0xa9, 0x05, 0x9c, 0xbb];
    let result = fetch_function_signature(&client, selector).await;
    let sigs = result.expect("expected signatures for transfer selector");
    assert!(
        sigs.iter().any(|s| s == "transfer(address,uint256)"),
        "expected transfer(address,uint256) in {sigs:?}"
    );
}

#[tokio::test]
#[ignore]
async fn fetch_unknown_selector_returns_none() {
    let client = reqwest::Client::new();
    // Random unlikely selector
    let selector = [0xff, 0xfe, 0xfd, 0xfc];
    let result = fetch_function_signature(&client, selector).await;
    assert!(result.is_none(), "expected None for unknown selector");
}
