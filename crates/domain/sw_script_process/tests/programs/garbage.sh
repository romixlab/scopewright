#!/bin/sh
# a message of three bytes that is none
printf "\003\000\000\000\377\377\377"
exec sleep 60
