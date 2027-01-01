FROM node:24-alpine AS build
WORKDIR /app
RUN apk add --no-cache python3 make g++
COPY package.json package-lock.json ./
RUN npm ci
COPY tsconfig.json ./
COPY src ./src
RUN npm run build

FROM node:24-alpine AS production-deps
WORKDIR /app
RUN apk add --no-cache python3 make g++
COPY package.json package-lock.json ./
RUN npm ci --omit=dev \
    && rm -rf node_modules/better-sqlite3/deps/sqlite3

FROM node:24-alpine AS runtime
ENV NODE_ENV=production TZ=UTC
WORKDIR /app
RUN apk add --no-cache --upgrade tzdata busybox busybox-binsh ssl_client \
    && mkdir -p /run/config /var/lib/goal-tracker \
    && rm -rf /usr/local/lib/node_modules/npm /usr/local/bin/npm /usr/local/bin/npx \
    && chown node:node /var/lib/goal-tracker
COPY --from=production-deps --chown=node:node /app/node_modules ./node_modules
COPY --from=production-deps --chown=node:node /app/package.json ./package.json
COPY --from=build --chown=node:node /app/dist ./dist
COPY --from=build --chown=node:node /app/src/templates ./templates
COPY --from=build --chown=node:node /app/src/public ./public
USER node
EXPOSE 3000
CMD ["node", "dist/main.js"]
