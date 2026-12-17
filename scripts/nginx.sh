
#!/bin/sh
set -e

echo "============================================="
if [ "${USE_TOR}" = "true" ]; then
    echo "Nginx wrapper: Waiting for Tor to be ready..."
else
    echo "Nginx wrapper: Tor disabled — skipping Tor check."
fi
echo "============================================="

if [ "${USE_TOR}" = "true" ]; then
    MAX_WAIT=180
    WAIT_INTERVAL=5

    for i in $(seq 1 $((MAX_WAIT / WAIT_INTERVAL))); do
        if [ -f /var/lib/tor/hidden_service/hostname ]; then
            TOR_SERVER=$(cat /var/lib/tor/hidden_service/hostname | tr -d '\n\r')
            echo "✅ Tor onion address ready: ${TOR_SERVER}"
            break
        fi

        echo "Tor is not ready... wait (${WAIT_INTERVAL}s)"
        sleep $WAIT_INTERVAL
    done

    if [ ! -f /var/lib/tor/hidden_service/hostname ]; then
        echo "ERROR: Timeout waiting for onion address after ${MAX_WAIT} seconds"
        echo "Tor log:"
        tail -n 50 /var/log/tor/notices.log || echo "No log file found"
        exit 1
    fi

    export TOR_SERVER="${TOR_SERVER}"

    if grep -q "%%TOR_SERVER%%" "${NGINX_DIR}/http.d/default.conf" &> /dev/null; then
        sed -i "s/%%TOR_SERVER%%/$TOR_SERVER/g" ${NGINX_DIR}/http.d/default.conf
    fi
else
    # Remove %%TOR_SERVER%% placeholder so nginx server_name doesn't have trailing space
    if grep -q "%%TOR_SERVER%%" "${NGINX_DIR}/http.d/default.conf" &> /dev/null; then
        sed -i "s/%%TOR_SERVER%%//g" ${NGINX_DIR}/http.d/default.conf
    fi
fi

# The backend chowns /var/run/backend.sock to nginx:nginx 0660 before it
# starts serving, so the nginx worker (uid 1000) can connect without the
# socket being world-writable. If nginx starts first, the socket does not
# exist yet and the first request will fail until the backend binds it.
if [ -S /var/run/backend.sock ]; then
    owner=$(stat -c '%U:%G' /var/run/backend.sock 2>/dev/null || echo unknown)
    echo "backend socket owner: $owner"
fi

echo "Nginx starting now..."
echo "============================================="

exec /usr/local/openresty/nginx/sbin/nginx -g "daemon off;"
