use actix_web::{web, Error, HttpRequest, HttpResponse};
use actix_ws::Message;
use futures::StreamExt;
use crate::ws::EventBus;

pub async fn ws_handler(
    req: HttpRequest,
    stream: web::Payload,
    event_bus: web::Data<EventBus>,
) -> Result<HttpResponse, Error> {
    let (resp, mut session, mut msg_stream) = actix_ws::handle(&req, stream)?;

    let mut rx = event_bus.subscribe();

    actix_web::rt::spawn(async move {
        loop {
            tokio::select! {
                Some(msg) = msg_stream.next() => {
                    match msg {
                        Ok(Message::Ping(bytes)) => {
                            if session.pong(&bytes).await.is_err() { break; }
                        }
                        Ok(Message::Close(_)) | Err(_) => break,
                        _ => {}
                    }
                }
                Ok(event) = rx.recv() => {
                    match serde_json::to_string(&event) {
                        Ok(json) => {
                            if session.text(json).await.is_err() { break; }
                        }
                        Err(_) => {}
                    }
                }
                else => break,
            }
        }
        let _ = session.close(None).await;
    });

    Ok(resp)
}
