FROM python:3.12-slim
WORKDIR /app

COPY sdk/python /app/sdk/python
COPY examples/telegram-bot/bot.py /app/bot.py

RUN pip install --no-cache-dir /app/sdk/python

CMD ["python", "-u", "/app/bot.py"]
