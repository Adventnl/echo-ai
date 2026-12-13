use super::*;

async fn test_turn(script: &str) -> (tempfile::TempDir, Box<dyn ProviderSession>) {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("reply.sh");
    std::fs::write(&path, script).unwrap();
    let provider = LocalCommandProvider::new(PathBuf::from("/bin/sh"), path);
    let mut turn = provider.open().await.unwrap();
    let voiced = [500_i16.to_le_bytes(); 480].concat();
    turn.append(Bytes::from(voiced)).await.unwrap();
    turn.finish_input().await.unwrap();
    assert!(matches!(
        turn.next_event().await.unwrap(),
        ProviderEvent::SpeechStarted
    ));
    assert!(matches!(
        turn.next_event().await.unwrap(),
        ProviderEvent::SpeechEnded
    ));
    (directory, turn)
}

#[tokio::test]
async fn returns_pcm_and_completes() {
    let (_directory, mut turn) = test_turn("cat \"$1\" > \"$2\"").await;
    assert!(matches!(
        turn.next_event().await.unwrap(),
        ProviderEvent::Audio(pcm) if pcm.len() == 960
    ));
    assert!(matches!(
        turn.next_event().await.unwrap(),
        ProviderEvent::Completed
    ));
}

#[tokio::test]
async fn reports_missing_authorization_and_invalid_audio() {
    let (_directory, mut turn) = test_turn("exit 3").await;
    assert!(matches!(
        turn.next_event().await,
        Err(ProviderError::Authentication)
    ));

    turn.cancel().await.unwrap();

    let (_directory, mut turn) = test_turn("printf 1 > \"$2\"").await;
    assert!(matches!(
        turn.next_event().await,
        Err(ProviderError::Response)
    ));
    turn.cancel().await.unwrap();
}

#[tokio::test]
async fn reports_usage_limit() {
    let (_directory, mut turn) = test_turn("exit 4").await;
    assert!(matches!(
        turn.next_event().await,
        Err(ProviderError::UsageLimit)
    ));
}
