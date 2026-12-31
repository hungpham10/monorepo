#!/bin/sh
set -e

if [ "$USE_ALLOY" != "true" ]; then
    exec sleep 315576000
fi

# Secret prod dùng tên GRAFANA_CLOUD_METRIC_* / GRAFANA_CLOUD_TEMPO_*; Alloy đọc
# PROM_*/LOKI_*. Map sang để cấu hình chỉ cần thêm URL là chạy.
GRAFANA_CLOUD_PROM_USER="${GRAFANA_CLOUD_PROM_USER:-${GRAFANA_CLOUD_METRIC_ID:-}}"
GRAFANA_CLOUD_PROM_KEY="${GRAFANA_CLOUD_PROM_KEY:-${GRAFANA_CLOUD_METRIC_TOKEN:-}}"
GRAFANA_CLOUD_LOKI_USER="${GRAFANA_CLOUD_LOKI_USER:-${GRAFANA_CLOUD_LOG_ID:-}}"
GRAFANA_CLOUD_LOKI_KEY="${GRAFANA_CLOUD_LOKI_KEY:-${GRAFANA_CLOUD_LOG_TOKEN:-}}"
export GRAFANA_CLOUD_PROM_USER GRAFANA_CLOUD_PROM_KEY \
    GRAFANA_CLOUD_LOKI_USER GRAFANA_CLOUD_LOKI_KEY

# Chỉ nạp pipeline đã có endpoint: remote_write với URL rỗng sẽ retry từng batch
# và ghi warn liên tục ("unsupported protocol scheme \"\"").
CONFIGS=""
if [ -n "$GRAFANA_CLOUD_LOKI_URL" ]; then
    CONFIGS="$CONFIGS /etc/alloy/logs.alloy"
fi
if [ -n "$GRAFANA_CLOUD_PROM_URL" ]; then
    CONFIGS="$CONFIGS /etc/alloy/metrics.alloy"
fi

if [ -z "$CONFIGS" ]; then
    echo "alloy: GRAFANA_CLOUD_PROM_URL/LOKI_URL chưa cấu hình — tắt collector để tránh retry vô hạn"
    exec sleep 315576000
fi

# `alloy run` chỉ nhận một file cấu hình: ghép các pipeline đã bật.
mkdir -p /tmp/alloy
cat $CONFIGS > /tmp/alloy/config.alloy
exec /usr/bin/alloy run /tmp/alloy/config.alloy --storage.path=/tmp/alloy-data
