use crate::error::{codes, AppError};
use std::{collections::HashMap, sync::Mutex, time::Duration};
use tokio::sync::oneshot;

pub(super) type Ack = oneshot::Sender<bool>;
pub(super) type Request = oneshot::Receiver<Ack>;

// Per driver instance: identical editor IDs on two connections cannot interact.
// Keep a consumed slot reserved until the original exchange finishes.
#[derive(Default)]
pub(super) struct Queries(Mutex<HashMap<String, Option<oneshot::Sender<Ack>>>>);

pub(super) struct Registration<'a> {
    registry: &'a Queries,
    id: &'a str,
}

impl Drop for Registration<'_> {
    fn drop(&mut self) {
        self.registry.0.lock().unwrap().remove(self.id);
    }
}

impl Queries {
    pub fn register<'a>(&'a self, id: &'a str) -> Result<(Registration<'a>, Request), AppError> {
        let mut queries = self.0.lock().unwrap();
        if id.is_empty() || queries.contains_key(id) {
            return Err(AppError::validation("Missing or duplicate JDBC query ID"));
        }
        let (tx, rx) = oneshot::channel();
        queries.insert(id.to_owned(), Some(tx));
        Ok((Registration { registry: self, id }, rx))
    }

    pub async fn cancel(&self, id: &str) -> bool {
        let request = self.0.lock().unwrap().get_mut(id).and_then(Option::take);
        let Some(request) = request else { return false };
        let (tx, rx) = oneshot::channel();
        if request.send(tx).is_err() {
            return false;
        }
        // A driver can ignore Statement.cancel(). Never report success merely
        // because the request was delivered, or kill the entire JDBC session.
        matches!(
            tokio::time::timeout(Duration::from_secs(5), rx).await,
            Ok(Ok(true))
        )
    }
}

pub(super) fn cancelled() -> AppError {
    AppError::Query {
        code: codes::QUERY_CANCELLED,
        message: "JDBC query cancelled".into(),
        source: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn requests_are_scoped_and_require_confirmation() {
        let queries = Queries::default();
        let (guard, rx) = queries.register("a").unwrap();
        assert!(!queries.cancel("b").await);
        assert!(!Queries::default().cancel("a").await);
        let (accepted, _) = tokio::join!(queries.cancel("a"), async {
            let ack = rx.await.unwrap();
            assert!(!queries.cancel("a").await);
            assert!(queries.register("a").is_err());
            ack.send(false).unwrap();
        });
        assert!(!accepted);
        drop(guard);
        let (guard, _) = queries.register("a").unwrap();
        drop(guard);
        assert!(!queries.cancel("a").await);
    }
}
