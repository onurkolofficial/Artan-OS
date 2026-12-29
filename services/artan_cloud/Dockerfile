FROM python:3.12-slim

ENV PYTHONDONTWRITEBYTECODE=1 \
    PYTHONUNBUFFERED=1 \
    PORT=8080 \
    RELEASES_DIR=/app/releases \
    DATA_DIR=/app/data

WORKDIR /app

RUN useradd --create-home --uid 10001 artan
COPY server.py store_db.py portal.html /app/
RUN mkdir -p /app/releases/stable /app/releases/beta /app/data/store_packages /app/data/store_icons \
    && chown -R artan:artan /app

USER artan
EXPOSE 8080

CMD ["python3", "/app/server.py"]
