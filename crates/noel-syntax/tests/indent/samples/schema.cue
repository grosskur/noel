package cfg

import (
	"strings"
)

#Server: {
	host: string | *"localhost"
	port: int & >0 & <65536
	tags: [
		"web",
		"api",
	]
}

prod: #Server & {
	host: strings.ToLower("API.EXAMPLE.COM")
	port: 443
}
