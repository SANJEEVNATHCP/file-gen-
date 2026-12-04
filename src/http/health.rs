pub async fn health_check() -> &'static str {
    "ok"
}

#[cfg(test)]
mod tests {
    use super::health_check;

    #[tokio::test]
    async fn returns_a_healthy_status_body() {
        assert_eq!(health_check().await, "ok");
    }
}
