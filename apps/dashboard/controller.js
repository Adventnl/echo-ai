export async function request(path, { method = "GET", body, timeout = 5000 } = {}) {
  const headers = {};
  const token = localStorage.getItem("em_token");
  if (token) headers.Authorization = `Bearer ${token}`;
  if (body !== undefined) headers["Content-Type"] = "application/json";
  const response = await fetch(path, {
    method, headers, body: JSON.stringify(body), cache: "no-store",
    signal: AbortSignal.timeout(timeout),
  });
  const data = await response.json().catch(() => ({}));
  if (!response.ok) {
    const error = new Error(data.error || `Controller returned HTTP ${response.status}.`);
    error.status = response.status;
    throw error;
  }
  return data;
}
