# Auth

The auth service handles user creation, and JWT-based authentication and authorization.

# Endpoints

## 1. Sign-up

For the sake of this project, any sign-up using a unique, structurally valid email should result in the creation of new user.

POST /users

Request schema:
```json
{
  "type": "object",
  "properties": {
    "email_address": { "type": "string", "format": "email" },
    "password": { "type": "string" }
  },
  "required": ["email_address", "password"],
  "additionalProperties": false
}
```
It is left to the domain to determine acceptable formats for the password.

Responses:

`201 Created`
```json
{
  "type": "object",
  "properties": {
    "id": { "type": "string", "format": "uuid" }
  },
  "required": ["id"],
  "additionalProperties": false
}
```

`400 Bad Request` — schema violation (missing fields, invalid email format, password too short)

`409 Conflict` — email already registered

