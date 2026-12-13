use std::{future::Future, pin::Pin};

use echo_voice::ProviderError;
use echo_weather::{MAX_DAYS_AHEAD, WeatherClient};
use serde::Deserialize;
use serde_json::{Value, json};

use super::wire::{ResponseItem, Socket, send};

const NAME: &str = "weather_forecast";

pub(super) type Exchange =
    Pin<Box<dyn Future<Output = (Socket, Result<(), ProviderError>)> + Send>>;

pub(super) fn definition() -> Value {
    json!({
        "type": "function",
        "name": NAME,
        "description": "Get the daily forecast for a city in its local timezone. Use for live weather questions about today or the next six days.",
        "parameters": {
            "type": "object",
            "properties": {
                "place": {"type": "string", "description": "City, with region or country if supplied. For example, Moscow, Russia."},
                "days_ahead": {"type": "integer", "minimum": 0, "maximum": MAX_DAYS_AHEAD, "description": "0 means today, 1 means tomorrow."}
            },
            "required": ["place", "days_ahead"],
            "additionalProperties": false
        }
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Arguments {
    place: String,
    days_ahead: u8,
}

pub(super) struct Call {
    id: String,
    arguments: String,
}

impl Call {
    pub(super) fn from_output(output: Vec<ResponseItem>) -> Result<Option<Self>, ProviderError> {
        let mut call = None;
        for item in output {
            if let ResponseItem::FunctionCall {
                name,
                call_id,
                arguments,
            } = item
            {
                if call.is_some() || name != NAME || !(1..=128).contains(&call_id.len()) {
                    return Err(ProviderError::Response);
                }
                call = Some(Self {
                    id: call_id,
                    arguments,
                });
            }
        }
        Ok(call)
    }

    pub(super) fn start(self, client: WeatherClient, mut socket: Socket) -> Exchange {
        Box::pin(async move {
            let result = self.respond(&client, &mut socket).await;
            (socket, result)
        })
    }

    async fn respond(
        self,
        client: &WeatherClient,
        socket: &mut Socket,
    ) -> Result<(), ProviderError> {
        let output = match serde_json::from_str::<Arguments>(&self.arguments) {
            Ok(args) => match client.forecast(&args.place, args.days_ahead).await {
                Ok(forecast) => json!({"source": "Open-Meteo", "forecast": forecast}),
                Err(error) => json!({"error": error.to_string()}),
            },
            Err(_) => json!({"error": "invalid_location_or_day"}),
        };
        send(socket, &json!({
            "type": "conversation.item.create",
            "item": {"type": "function_call_output", "call_id": self.id, "output": output.to_string()}
        })).await?;
        send(
            socket,
            &json!({"type": "response.create", "response": {"tool_choice": "none"}}),
        )
        .await
    }
}
